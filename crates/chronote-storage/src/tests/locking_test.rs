//! 单实例锁探针（技术方案 5.6-2、U-08）：WAL 下 `locking_mode = EXCLUSIVE` 是否真的独占。

use std::time::Duration;

use super::TempDir;
use crate::tests::new_task_helper;
use crate::Db;

#[test]
fn exclusive_locking_blocks_second_connection_until_closed() {
    let tmp = TempDir::new();
    let path = tmp.db_path();
    {
        let mut db = Db::open(&path).unwrap();
        db.create_task(
            &new_task_helper("被独占锁保护的任务"),
            "2026-12-20T02:00:00.000Z",
        )
        .unwrap();

        // 第二个独立连接（模拟另一个进程打开同一个数据库）：读取被拒绝
        let other = rusqlite::Connection::open(&path).unwrap();
        other.busy_timeout(Duration::from_millis(100)).unwrap();
        let read = other.query_row("SELECT count(*) FROM tasks", [], |row| row.get::<_, i64>(0));
        let err = read.expect_err("第二个连接不应能读取被独占锁定的数据库");
        let msg = err.to_string().to_ascii_lowercase();
        assert!(
            msg.contains("locked") || msg.contains("busy"),
            "应报数据库被锁，得到：{err}"
        );
        // 写同样被拒绝
        let write = other.execute("INSERT INTO meta (key, value) VALUES ('second', '1')", []);
        assert!(write.is_err(), "第二个连接不应能写入");
        drop(other);
    }

    // 第一个连接关闭（进程退出）后，独占锁释放：可以重新打开并读到数据
    let db = Db::open(&path).unwrap();
    assert_eq!(db.schema_version().unwrap().as_deref(), Some("1"));
    assert_eq!(db.list_tasks().unwrap().len(), 1);
}
