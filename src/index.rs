use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};
use rusqlite::functions::FunctionFlags;
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use tempfile::TempDir;

use crate::model::{Category, Metric, Node, NodeId, NodeKind, Sort, Totals};
use crate::treemap::TileNode;

#[derive(Clone, Debug)]
pub struct NewNode {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    pub name: String,
    pub kind: NodeKind,
    pub device: u64,
    pub inode: u64,
    pub modified: Option<i64>,
    pub nanos: i64,
    pub size: u64,
    pub apparent: u64,
    pub files: u64,
    pub category: Category,
}

pub struct Index {
    conn: Mutex<Connection>,
    path: PathBuf,
    _temp: Option<TempDir>,
}

impl Index {
    pub fn create_temp() -> Result<Self> {
        let temp = tempfile::Builder::new()
            .prefix("disktree-index-")
            .tempdir()
            .context("create temporary index directory")?;
        let path = temp.path().join("index.sqlite");
        let conn = Mutex::new(Connection::open(&path).context("open temporary index")?);
        init_schema(&conn)?;
        Ok(Self {
            conn,
            path,
            _temp: Some(temp),
        })
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let conn = Mutex::new(Connection::open(&path)?);
        init_schema(&conn)?;
        Ok(Self {
            conn,
            path,
            _temp: None,
        })
    }

    pub fn open_memory() -> Result<Self> {
        let conn = Mutex::new(Connection::open_in_memory()?);
        init_schema(&conn)?;
        Ok(Self {
            conn,
            path: PathBuf::new(),
            _temp: None,
        })
    }

    /// Create the indexes the UI queries need. Call once after the bulk insert and reduction.
    pub fn finalize(&mut self) -> Result<()> {
        self.conn.lock().unwrap().execute_batch(
            "CREATE UNIQUE INDEX IF NOT EXISTS nodes_parent_name ON nodes(parent, name);
             CREATE INDEX IF NOT EXISTS nodes_parent_size ON nodes(parent, size DESC);
             CREATE INDEX IF NOT EXISTS nodes_parent_apparent ON nodes(parent, apparent DESC);
             CREATE INDEX IF NOT EXISTS nodes_parent_files ON nodes(parent, files DESC);
             PRAGMA optimize;",
        )?;
        Ok(())
    }

    /// Insert many nodes in one transaction. Used by the scanner's reducer, which buffers rows
    /// and flushes in large batches to keep insert throughput high.
    pub fn insert_batch(&mut self, nodes: &[NewNode]) -> Result<()> {
        self.insert_nodes(nodes)
    }

    pub fn insert_nodes(&mut self, nodes: &[NewNode]) -> Result<()> {
        if nodes.is_empty() {
            return Ok(());
        }
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO nodes
                 (id, parent, name, kind, device, inode, modified, nanos, size, apparent, files, category)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            )?;
            for node in nodes {
                stmt.execute(params![
                    node.id,
                    node.parent,
                    node.name,
                    node.kind.as_i64(),
                    node.device as i64,
                    node.inode as i64,
                    node.modified,
                    node.nanos,
                    node.size as i64,
                    node.apparent as i64,
                    node.files as i64,
                    node.category.as_i64(),
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn reduce(&mut self) -> Result<()> {
        if self.path.as_os_str().is_empty() {
            let rows = {
                let conn = self.conn.lock().unwrap();
                let mut stmt = conn.prepare(
                    "SELECT id, parent, kind, size, apparent, files FROM nodes ORDER BY id DESC",
                )?;
                stmt.query_map([], |row| {
                    Ok(RowTotals {
                        id: row.get(0)?,
                        parent: row.get(1)?,
                        kind: row.get(2)?,
                        own: Totals {
                            size: row.get::<_, i64>(3)? as u64,
                            apparent: row.get::<_, i64>(4)? as u64,
                            files: row.get::<_, i64>(5)? as u64,
                        },
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
            };
            self.apply_reduce(rows)?;
        } else {
            let reader = Connection::open(&self.path)?;
            let mut stmt = reader.prepare(
                "SELECT id, parent, kind, size, apparent, files FROM nodes ORDER BY id DESC",
            )?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(RowTotals {
                        id: row.get(0)?,
                        parent: row.get(1)?,
                        kind: row.get(2)?,
                        own: Totals {
                            size: row.get::<_, i64>(3)? as u64,
                            apparent: row.get::<_, i64>(4)? as u64,
                            files: row.get::<_, i64>(5)? as u64,
                        },
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(stmt);
            self.apply_reduce(rows)?;
        }
        self.conn
            .lock()
            .unwrap()
            .execute_batch("PRAGMA shrink_memory;")?;
        Ok(())
    }

    fn apply_reduce(&mut self, rows: Vec<RowTotals>) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        {
            let mut update =
                tx.prepare("UPDATE nodes SET size = ?1, apparent = ?2, files = ?3 WHERE id = ?4")?;
            let mut pending: HashMap<NodeId, Totals> = HashMap::new();
            for row in rows {
                let totals = pending.remove(&row.id).unwrap_or(row.own);
                if let Some(parent) = row.parent {
                    pending.entry(parent).or_default().add(totals);
                }
                if row.kind == NodeKind::Directory.as_i64() {
                    update.execute(params![
                        totals.size as i64,
                        totals.apparent as i64,
                        totals.files as i64,
                        row.id
                    ])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn node(&self, id: NodeId) -> Result<Option<Node>> {
        let node = self
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT id, parent, name, kind, size, apparent, files, modified, category
                 FROM nodes WHERE id = ?1",
                params![id],
                row_to_node,
            )
            .optional()?;
        Ok(node)
    }

    pub fn root(&self) -> Result<Node> {
        self.node(0)?
            .context("index has no root node (scan may have been empty)")
    }

    pub fn path(&self, id: NodeId) -> Result<PathBuf> {
        let mut parts = Vec::new();
        let mut current = id;
        for _ in 0..4096 {
            let Some((parent, name)) = self
                .conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT parent, name FROM nodes WHERE id = ?1",
                    params![current],
                    |row| Ok((row.get::<_, Option<NodeId>>(0)?, row.get::<_, String>(1)?)),
                )
                .optional()?
            else {
                break;
            };
            parts.push(name);
            match parent {
                Some(parent) => current = parent,
                None => break,
            }
        }
        parts.reverse();
        let mut path = PathBuf::new();
        for part in parts {
            path.push(part);
        }
        Ok(path)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn children_page(
        &self,
        parent: NodeId,
        sort: Sort,
        metric: Metric,
        offset: usize,
        limit: usize,
        filter: Option<&str>,
        include_hidden: bool,
        reverse: bool,
    ) -> Result<Vec<Node>> {
        let (sql, values) = self.children_sql(
            parent,
            sort,
            metric,
            offset,
            limit,
            filter,
            include_hidden,
            false,
            reverse,
        );
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(values.iter()), row_to_node)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn child_count(
        &self,
        parent: NodeId,
        filter: Option<&str>,
        include_hidden: bool,
    ) -> Result<u64> {
        let (sql, values) = self.children_sql(
            parent,
            Sort::Metric,
            Metric::Disk,
            0,
            0,
            filter,
            include_hidden,
            true,
            false,
        );
        let count: i64 =
            self.conn
                .lock()
                .unwrap()
                .query_row(&sql, params_from_iter(values.iter()), |row| row.get(0))?;
        Ok(count.max(0) as u64)
    }

    #[allow(clippy::too_many_arguments)]
    fn children_sql(
        &self,
        parent: NodeId,
        sort: Sort,
        metric: Metric,
        offset: usize,
        limit: usize,
        filter: Option<&str>,
        include_hidden: bool,
        count: bool,
        reverse: bool,
    ) -> (String, Vec<Value>) {
        let mut sql = if count {
            String::from("SELECT COUNT(*) FROM nodes WHERE parent = ?1")
        } else {
            String::from(
                "SELECT id, parent, name, kind, size, apparent, files, modified, category
                 FROM nodes WHERE parent = ?1",
            )
        };
        let mut values = vec![Value::Integer(parent)];
        if !include_hidden {
            sql.push_str(" AND substr(name, 1, 1) <> '.'");
        }
        if let Some(filter) = filter.filter(|value| !value.is_empty()) {
            sql.push_str(" AND contains_fold(name, ?");
            sql.push_str(&(values.len() + 1).to_string());
            sql.push(')');
            values.push(Value::Text(filter.to_string()));
        }
        if !count {
            let field = match sort {
                Sort::Name => "name COLLATE NOCASE",
                Sort::Modified => "modified",
                Sort::Files => "files",
                Sort::Metric => match metric {
                    Metric::Disk => "size",
                    Metric::Apparent => "apparent",
                    Metric::Files => "files",
                },
            };
            let default_ascending = matches!(sort, Sort::Name);
            let ascending = if reverse {
                !default_ascending
            } else {
                default_ascending
            };
            let direction = if ascending { "ASC" } else { "DESC" };
            let order = format!("{field} {direction}, name COLLATE NOCASE ASC");
            sql.push_str(" ORDER BY ");
            sql.push_str(&order);
            sql.push_str(" LIMIT ?");
            sql.push_str(&(values.len() + 1).to_string());
            values.push(Value::Integer(limit as i64));
            sql.push_str(" OFFSET ?");
            sql.push_str(&(values.len() + 1).to_string());
            values.push(Value::Integer(offset as i64));
        }
        (sql, values)
    }

    /// Total number of directory nodes in the index (the whole tree, not just one level).
    pub fn directory_count(&self) -> Result<u64> {
        let count: i64 = self.conn.lock().unwrap().query_row(
            "SELECT COUNT(*) FROM nodes WHERE kind = 0",
            [],
            |row| row.get(0),
        )?;
        Ok(count.max(0) as u64)
    }

    pub fn child_totals(
        &self,
        parent: NodeId,
        filter: Option<&str>,
        include_hidden: bool,
    ) -> Result<Totals> {
        let mut sql = String::from(
            "SELECT COALESCE(SUM(size),0), COALESCE(SUM(apparent),0), COALESCE(SUM(files),0)
             FROM nodes WHERE parent = ?1",
        );
        let mut values = vec![Value::Integer(parent)];
        if !include_hidden {
            sql.push_str(" AND substr(name, 1, 1) <> '.'");
        }
        if let Some(filter) = filter.filter(|value| !value.is_empty()) {
            sql.push_str(" AND contains_fold(name, ?");
            sql.push_str(&(values.len() + 1).to_string());
            sql.push(')');
            values.push(Value::Text(filter.to_string()));
        }
        let totals =
            self.conn
                .lock()
                .unwrap()
                .query_row(&sql, params_from_iter(values.iter()), |row| {
                    Ok(Totals {
                        size: row.get::<_, i64>(0)? as u64,
                        apparent: row.get::<_, i64>(1)? as u64,
                        files: row.get::<_, i64>(2)? as u64,
                    })
                })?;
        Ok(totals)
    }

    pub fn preview(
        &self,
        parent: NodeId,
        metric: Metric,
        budget: usize,
        include_hidden: bool,
        filter: Option<&str>,
        max_depth: u8,
    ) -> Result<Vec<TileNode>> {
        let mut nodes = Vec::new();
        let mut queue = VecDeque::new();
        queue.push_back((parent, 1u8));

        while let Some((dir, depth)) = queue.pop_front() {
            if nodes.len() >= budget {
                break;
            }
            let total_count = self.child_count(dir, filter, include_hidden)?;
            if total_count == 0 {
                continue;
            }
            let remaining = budget.saturating_sub(nodes.len());
            if remaining == 0 {
                break;
            }
            // Split the remaining budget between this level's children and deeper levels so the
            // map keeps a usable nesting depth.
            let depth_left = (max_depth.saturating_sub(depth) + 1) as usize;
            let share = (remaining / depth_left).max(1);
            let limit = 64usize.min(share);
            let children = self.children_page(
                dir,
                Sort::Metric,
                metric,
                0,
                limit,
                filter,
                include_hidden,
                false,
            )?;
            let fetched_count = children.len() as u64;
            for child in &children {
                nodes.push(TileNode {
                    id: child.id,
                    parent: Some(dir),
                    name: child.name.clone(),
                    kind: child.kind,
                    size: child.size,
                    apparent: child.apparent,
                    files: child.files,
                    category: child.category,
                    depth,
                    aggregate: false,
                });
                if child.kind.is_dir() && depth < max_depth && nodes.len() < budget {
                    queue.push_back((child.id, depth + 1));
                }
            }

            if fetched_count < total_count {
                let all = self.child_totals(dir, filter, include_hidden)?;
                let fetched = children.iter().fold(Totals::default(), |mut acc, child| {
                    acc.add(Totals {
                        size: child.size,
                        apparent: child.apparent,
                        files: child.files,
                    });
                    acc
                });
                let remainder = Totals {
                    size: all.size.saturating_sub(fetched.size),
                    apparent: all.apparent.saturating_sub(fetched.apparent),
                    files: all.files.saturating_sub(fetched.files),
                };
                // Give the remainder a positive weight so it takes its share of the map instead of
                // being treated as an empty sliver.
                let weight = match metric {
                    Metric::Disk => remainder.size,
                    Metric::Apparent => remainder.apparent,
                    Metric::Files => remainder.files,
                };
                if weight == 0 {
                    continue;
                }
                nodes.push(TileNode {
                    id: -dir - 1,
                    parent: Some(dir),
                    name: (total_count - fetched_count).to_string(),
                    kind: NodeKind::Directory,
                    size: remainder.size,
                    apparent: remainder.apparent,
                    files: remainder.files,
                    category: Category::Other,
                    depth,
                    aggregate: true,
                });
                if nodes.len() > budget {
                    nodes.pop();
                }
            }
        }

        nodes.truncate(budget);
        Ok(nodes)
    }

    /// Remove a node and all of its descendants, then subtract the removed totals from every
    /// ancestor so the rest of the index stays consistent.
    pub fn remove_subtree(&mut self, id: NodeId) -> Result<()> {
        let Some(node) = self.node(id)? else {
            return Ok(());
        };
        let mut ancestors = Vec::new();
        let mut current = node.parent;
        while let Some(parent) = current {
            let Some(parent_node) = self.node(parent)? else {
                break;
            };
            ancestors.push(parent_node.id);
            current = parent_node.parent;
        }
        let totals = Totals {
            size: node.size,
            apparent: node.apparent,
            files: node.files,
        };
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute(
            "WITH RECURSIVE sub(id) AS (
                 SELECT id FROM nodes WHERE id = ?1
                 UNION ALL
                 SELECT n.id FROM nodes n JOIN sub ON n.parent = sub.id
             )
             DELETE FROM nodes WHERE id IN (SELECT id FROM sub)",
            params![id],
        )?;
        {
            let mut update = tx.prepare(
                "UPDATE nodes
                 SET size = MAX(0, size - ?1),
                     apparent = MAX(0, apparent - ?2),
                     files = MAX(0, files - ?3)
                 WHERE id = ?4",
            )?;
            for ancestor in ancestors {
                update.execute(params![
                    totals.size as i64,
                    totals.apparent as i64,
                    totals.files as i64,
                    ancestor
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Resolve a visible path back to a node id without modifying the index.
    pub fn node_id_by_path(&self, path: &Path, root: &Path) -> Result<Option<NodeId>> {
        let Ok(relative) = path.strip_prefix(root) else {
            return Ok(None);
        };
        let mut current = 0;
        for component in relative.components() {
            let name = component.as_os_str().to_string_lossy().to_string();
            let next: Option<NodeId> = self
                .conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT id FROM nodes WHERE parent = ?1 AND name = ?2",
                    params![current, name],
                    |row| row.get(0),
                )
                .optional()?;
            match next {
                Some(id) => current = id,
                None => return Ok(None),
            }
        }
        Ok(Some(current))
    }

    /// Resolve a visible path back to a node id and remove that subtree.
    pub fn remove_subtree_by_path(&mut self, path: &Path, root: &Path) -> Result<Vec<NodeId>> {
        let Ok(relative) = path.strip_prefix(root) else {
            return Ok(Vec::new());
        };
        let mut current = 0;
        for component in relative.components() {
            let name = component.as_os_str().to_string_lossy().to_string();
            let next: Option<NodeId> = self
                .conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT id FROM nodes WHERE parent = ?1 AND name = ?2",
                    params![current, name],
                    |row| row.get(0),
                )
                .optional()?;
            match next {
                Some(id) => current = id,
                None => return Ok(Vec::new()),
            }
        }
        if current == 0 {
            return Ok(Vec::new());
        }
        self.remove_subtree(current)?;
        Ok(vec![current])
    }

    pub fn conn_mut(&mut self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap()
    }
}

#[derive(Clone, Copy)]
struct RowTotals {
    id: NodeId,
    parent: Option<NodeId>,
    kind: i64,
    own: Totals,
}

fn init_schema(conn: &Mutex<Connection>) -> Result<()> {
    conn.lock().unwrap().execute_batch(
        "PRAGMA page_size = 4096;
         PRAGMA cache_size = -8192;
         PRAGMA temp_store = FILE;
         PRAGMA mmap_size = 0;
         PRAGMA synchronous = OFF;
         PRAGMA journal_mode = DELETE;
         PRAGMA auto_vacuum = FULL;

         CREATE TABLE IF NOT EXISTS nodes (
             id        INTEGER PRIMARY KEY,
             parent    INTEGER,
             name      TEXT NOT NULL,
             kind      INTEGER NOT NULL,
             device    INTEGER NOT NULL,
             inode     INTEGER NOT NULL,
             modified  INTEGER,
             nanos     INTEGER NOT NULL DEFAULT 0,
             size      INTEGER NOT NULL,
             apparent  INTEGER NOT NULL,
             files     INTEGER NOT NULL,
             category  INTEGER NOT NULL DEFAULT 9
         );

         -- Secondary indexes are created by `finalize()` after the bulk insert and reduction:
         -- maintaining four indexes while appending every node dominates scan time.
         ",
    )?;
    conn.lock().unwrap().create_scalar_function(
        "contains_fold",
        2,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let name: String = ctx.get(0)?;
            let needle: String = ctx.get(1)?;
            Ok(name.to_lowercase().contains(&needle.to_lowercase()))
        },
    )?;
    Ok(())
}

fn row_to_node(row: &rusqlite::Row<'_>) -> rusqlite::Result<Node> {
    Ok(Node {
        id: row.get(0)?,
        parent: row.get(1)?,
        name: row.get(2)?,
        kind: NodeKind::from_i64(row.get(3)?),
        size: row.get::<_, i64>(4)? as u64,
        apparent: row.get::<_, i64>(5)? as u64,
        files: row.get::<_, i64>(6)? as u64,
        modified: row.get(7)?,
        category: Category::from_i64(row.get(8)?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: i64, parent: Option<i64>, name: &str, kind: NodeKind, size: u64) -> NewNode {
        NewNode {
            id,
            parent,
            name: name.to_string(),
            kind,
            device: 1,
            inode: id as u64,
            modified: Some(0),
            nanos: 0,
            size,
            apparent: size,
            files: u64::from(kind == NodeKind::File),
            category: Category::Other,
        }
    }

    #[test]
    fn reduce_totals() {
        let mut index = Index::open_memory().unwrap();
        index
            .insert_nodes(&[
                node(0, None, "/", NodeKind::Directory, 0),
                node(1, Some(0), "a", NodeKind::Directory, 0),
                node(2, Some(1), "one", NodeKind::File, 100),
                node(3, Some(1), "two", NodeKind::File, 50),
                node(4, Some(0), "b", NodeKind::File, 25),
            ])
            .unwrap();
        index.reduce().unwrap();
        assert_eq!(index.node(1).unwrap().unwrap().size, 150);
        assert_eq!(index.node(0).unwrap().unwrap().size, 175);
        assert_eq!(index.node(0).unwrap().unwrap().files, 3);
    }

    #[test]
    fn page_and_filter() {
        let mut index = Index::open_memory().unwrap();
        index
            .insert_nodes(&[
                node(0, None, "/", NodeKind::Directory, 0),
                node(1, Some(0), "alpha", NodeKind::File, 10),
                node(2, Some(0), ".hidden", NodeKind::File, 20),
                node(3, Some(0), "Beta", NodeKind::File, 30),
            ])
            .unwrap();
        index.reduce().unwrap();
        let all = index
            .children_page(0, Sort::Metric, Metric::Disk, 0, 10, None, true, false)
            .unwrap();
        assert_eq!(all.len(), 3);
        let visible = index
            .children_page(0, Sort::Metric, Metric::Disk, 0, 10, None, false, false)
            .unwrap();
        assert_eq!(visible.len(), 2);
        let filtered = index
            .children_page(
                0,
                Sort::Metric,
                Metric::Disk,
                0,
                10,
                Some("alp"),
                false,
                false,
            )
            .unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "alpha");

        let ascending = index
            .children_page(0, Sort::Metric, Metric::Disk, 0, 10, None, true, true)
            .unwrap();
        assert_eq!(ascending.first().unwrap().name, "alpha");
        assert_eq!(ascending.last().unwrap().name, "Beta");
    }

    #[test]
    fn preview_aggregates_remainder() {
        let mut index = Index::open_memory().unwrap();
        let mut nodes = vec![node(0, None, "/", NodeKind::Directory, 0)];
        for i in 1..=10 {
            nodes.push(node(i, Some(0), &format!("f{i}"), NodeKind::File, i as u64));
        }
        index.insert_nodes(&nodes).unwrap();
        index.reduce().unwrap();
        let preview = index.preview(0, Metric::Disk, 5, false, None, 3).unwrap();
        assert!(preview.iter().any(|node| node.aggregate));
    }
}
