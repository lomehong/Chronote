//! 笔记 ↔ 笔记链接索引、未链接提及与分层标签（技术方案 §33）。

use chronote_core::views::links::MentionKind;
use rusqlite::Connection;

use super::{TempDir, TestDb, LATER, LATER2, NOW};
use crate::Db;

#[test]
fn saving_note_syncs_link_index_and_removing_link_clears_it() {
    let mut t = TestDb::new();
    let a = t.db.create_note("甲", "甲的正文", NOW).unwrap();
    let b = t.db.create_note("乙", "乙的正文", NOW).unwrap();
    assert!(t.db.note_links_around(&a.id).unwrap().0.is_empty());

    let with_link = format!(
        "看 [《甲》](chronote-note://{}#h=%E7%AC%AC%E4%B8%80%E8%8A%82)",
        a.id
    );
    t.db.update_note(&b.id, "乙", &with_link, LATER).unwrap();
    let (incoming, _) = t.db.note_links_around(&a.id).unwrap();
    assert_eq!(incoming.len(), 1);
    assert_eq!(incoming[0].from_note_id, b.id);
    assert_eq!(incoming[0].to_note_id, a.id);
    assert_eq!(incoming[0].anchor, "h=%E7%AC%AC%E4%B8%80%E8%8A%82");
    let (_, outgoing) = t.db.note_links_around(&b.id).unwrap();
    assert_eq!(outgoing.len(), 1);

    // 再次保存去掉链接 → 索引同步删除
    t.db.update_note(&b.id, "乙", "没有链接了", LATER2).unwrap();
    assert!(t.db.note_links_around(&a.id).unwrap().0.is_empty());
    assert!(t.db.note_links_around(&b.id).unwrap().1.is_empty());
}

#[test]
fn links_to_missing_notes_are_not_indexed_and_purge_cascades() {
    let mut t = TestDb::new();
    let a = t.db.create_note("甲", "正文", NOW).unwrap();
    let b =
        t.db.create_note(
            "乙",
            &format!(
                "[缺](chronote-note://nope) 和 [甲](chronote-note://{})",
                a.id
            ),
            NOW,
        )
        .unwrap();
    let (incoming, _) = t.db.note_links_around(&a.id).unwrap();
    assert_eq!(incoming.len(), 1, "指向不存在笔记的链接不建索引");

    // 移入回收站不清索引（从回收站恢复后还在）
    t.db.trash_note(&a.id, LATER).unwrap();
    assert_eq!(t.db.note_links_around(&a.id).unwrap().0.len(), 1);

    // 永久删除：外键级联删掉指向它的索引行（正文里的链接语法仍保留）
    t.db.purge_note(&a.id).unwrap();
    assert!(t.db.note_links_around(&b.id).unwrap().1.is_empty());
    let body = t.db.get_note(&b.id).unwrap().unwrap().body;
    assert!(body.contains(&format!("chronote-note://{}", a.id)));
}

#[test]
fn note_link_add_converts_mention_and_remove_restores_text() {
    let mut t = TestDb::new();
    let target = t.db.create_note("知识地图", "目标正文", NOW).unwrap();
    let src =
        t.db.create_note("来源", "先看《知识地图》然后看 知识地图", NOW)
            .unwrap();

    // 未链接提及：同一篇里两种都有时取书名号，摘要包住整个书名号引用
    let mentions = t.db.note_mentions(&target.id).unwrap();
    assert_eq!(mentions.len(), 1);
    assert_eq!(mentions[0].note_id, src.id);
    assert_eq!(mentions[0].kind, MentionKind::Bracketed);
    assert!(
        mentions[0].excerpt.contains("【《知识地图》】"),
        "{}",
        mentions[0].excerpt
    );

    // 转为链接：改的是来源笔记正文（优先改书名号那处），旧内容记入历史版本
    assert!(t
        .db
        .note_link_add(&src.id, &target.id, "知识地图", LATER)
        .unwrap());
    let after = t.db.get_note(&src.id).unwrap().unwrap();
    assert_eq!(
        after.body,
        format!(
            "先看[《知识地图》](chronote-note://{})然后看 知识地图",
            target.id
        )
    );
    let revs = t.db.list_note_revisions(&src.id).unwrap();
    assert_eq!(revs.len(), 1, "转为链接走 update_note 路径，留历史版本");
    assert!(
        t.db.note_mentions(&target.id).unwrap().is_empty(),
        "已链接的来源不再算未链接提及"
    );
    let (incoming, _) = t.db.note_links_around(&target.id).unwrap();
    assert_eq!(incoming.len(), 1);
    let link_id = incoming[0].id.clone();

    // 再点一次转为链接：正文里已经没有该目标之外的提及？已含同一目标链接 → 不动
    assert!(!t
        .db
        .note_link_add(&src.id, &target.id, "知识地图", LATER)
        .unwrap());

    // 解除链接：还原成链接文字，再记一条历史
    assert!(t.db.note_link_remove(&link_id, LATER2).unwrap());
    let back = t.db.get_note(&src.id).unwrap().unwrap();
    assert_eq!(back.body, "先看《知识地图》然后看 知识地图");
    assert_eq!(t.db.list_note_revisions(&src.id).unwrap().len(), 2);
    assert!(t.db.note_links_around(&target.id).unwrap().0.is_empty());
}

#[test]
fn mentions_exclude_self_and_linked_sources_and_refresh_after_edits() {
    let mut t = TestDb::new();
    let target = t.db.create_note("复盘方法", "复盘方法的正文", NOW).unwrap();
    let b = t.db.create_note("乙", "提到复盘方法的一篇", NOW).unwrap();
    let c = t.db.create_note("丙", "看《复盘方法》", NOW).unwrap();
    let _d = t.db.create_note("丁", "无关", NOW).unwrap();

    let m = t.db.note_mentions(&target.id).unwrap();
    assert_eq!(m.len(), 2, "排除自己与无关笔记");
    assert_eq!(m[0].note_id, b.id);
    assert_eq!(m[0].kind, MentionKind::Title);
    assert_eq!(m[1].note_id, c.id);
    assert_eq!(m[1].kind, MentionKind::Bracketed);

    // 改写 b 加上链接 → 缓存失效，b 不再算未链接提及
    t.db.update_note(
        &b.id,
        "乙",
        &format!("[复盘方法](chronote-note://{})", target.id),
        LATER,
    )
    .unwrap();
    let m2 = t.db.note_mentions(&target.id).unwrap();
    assert_eq!(m2.len(), 1);
    assert_eq!(m2[0].note_id, c.id);

    // 回收站里的来源不算；恢复后回来
    t.db.trash_note(&c.id, LATER).unwrap();
    assert!(t.db.note_mentions(&target.id).unwrap().is_empty());
    t.db.restore_note(&c.id).unwrap();
    assert_eq!(t.db.note_mentions(&target.id).unwrap().len(), 1);

    // 标题改掉：旧标题的提及消失（缓存随 update_note 失效）
    t.db.update_note(&target.id, "复盘流程", "正文", LATER2)
        .unwrap();
    assert!(t.db.note_mentions(&target.id).unwrap().is_empty());
}

/// §36：提及扫描回到流式全扫之后，结果必须与旧的「LIKE 粗筛 + 同一个 find」逐条相同——旧实现留在这里当预言机。
/// 覆盖：裸标题、书名号、同一篇两种都有取书名号、ASCII 大小写（LIKE 不区分而精确判定区分——粗筛会多取
/// 大小写不同的那篇、精确判定把它排除）、标题里的 `%` / `_` 字面量、已链接来源、自己、回收站来源、标题首尾空白。
#[test]
fn note_mentions_match_legacy_like_prefilter() {
    use chronote_core::views::links::NoteMention;
    use std::collections::HashSet;

    fn legacy(
        conn: &Connection,
        target_id: &str,
        target_title: &str,
        linked: &HashSet<String>,
    ) -> Vec<NoteMention> {
        let title = target_title.trim();
        let pattern = format!("%{}%", crate::links::escape_like(title));
        let mut stmt = conn
            .prepare(
                "SELECT id, body FROM notes WHERE deleted_at IS NULL AND id != ?2 AND body LIKE ?1 ESCAPE '\\'",
            )
            .unwrap();
        let rows = stmt
            .query_map(rusqlite::params![pattern, target_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .unwrap();
        let bracketed = format!("《{title}》");
        let mut out = Vec::new();
        for row in rows {
            let (id, body) = row.unwrap();
            if linked.contains(&id) {
                continue;
            }
            let (kind, at, hit_len) = if let Some(at) = body.find(&bracketed) {
                (MentionKind::Bracketed, at, bracketed.chars().count())
            } else if let Some(at) = body.find(title) {
                (MentionKind::Title, at, title.chars().count())
            } else {
                continue;
            };
            out.push(NoteMention {
                note_id: id,
                kind,
                excerpt: crate::mentions::excerpt_around(&body, at, hit_len),
            });
        }
        out
    }

    let mut t = TestDb::new();
    let target =
        t.db.create_note("Rust 100%_笔记", "自己的正文", NOW)
            .unwrap();
    // 小写的 rust：LIKE 粗筛取得出来，精确判定排除——两种实现都不算它
    let _bare_case =
        t.db.create_note("乙", "提到 rust 100%_笔记 的小写版本", NOW)
            .unwrap();
    let exact = t.db.create_note("丙", "看 Rust 100%_笔记", NOW).unwrap();
    let bracket = t.db.create_note("丁", "看《Rust 100%_笔记》", NOW).unwrap();
    let both =
        t.db.create_note("戊", "Rust 100%_笔记 与《Rust 100%_笔记》", NOW)
            .unwrap();
    let linked_src =
        t.db.create_note("己", "[Rust 100%_笔记](chronote-note://links-here)", NOW)
            .unwrap();
    t.db.update_note(
        &linked_src.id,
        "己",
        &format!("已链接 [Rust 100%_笔记](chronote-note://{})", target.id),
        LATER,
    )
    .unwrap();
    let trashed =
        t.db.create_note("庚", "回收站里提到 Rust 100%_笔记", NOW)
            .unwrap();
    t.db.trash_note(&trashed.id, LATER).unwrap();
    let _unrelated = t.db.create_note("辛", "完全无关", NOW).unwrap();

    let linked: HashSet<String> = {
        let mut stmt =
            t.db.conn
                .prepare("SELECT from_note_id FROM note_links WHERE to_note_id = ?1")
                .unwrap();
        let rows = stmt
            .query_map([target.id.as_str()], |row| row.get::<_, String>(0))
            .unwrap();
        let mut set = HashSet::new();
        for row in rows {
            set.insert(row.unwrap());
        }
        set
    };
    assert!(linked.contains(&linked_src.id), "链接索引已建");
    let got = t.db.note_mentions(&target.id).unwrap();
    assert_eq!(
        got,
        legacy(&t.db.conn, &target.id, "Rust 100%_笔记", &linked)
    );
    assert_eq!(
        got.iter().map(|m| m.note_id.as_str()).collect::<Vec<_>>(),
        vec![exact.id.as_str(), bracket.id.as_str(), both.id.as_str()]
    );
    assert_eq!(got[0].kind, MentionKind::Title);
    assert_eq!(got[1].kind, MentionKind::Bracketed, "书名号引用");
    assert_eq!(
        got[2].kind,
        MentionKind::Bracketed,
        "同一篇两种都有取书名号"
    );

    // 标题带首尾空白：两边都按 trim 后的标题判定
    let target2 = t.db.create_note("  复盘方法 ", "正文", NOW).unwrap();
    let _src2 = t.db.create_note("子", "提到复盘方法", NOW).unwrap();
    let got2 = t.db.note_mentions(&target2.id).unwrap();
    assert_eq!(got2.len(), 1);
    assert_eq!(
        got2,
        legacy(&t.db.conn, &target2.id, "  复盘方法 ", &HashSet::new())
    );
}

#[test]
fn mentions_cache_survives_unrelated_or_own_body_saves() {
    let mut t = TestDb::new();
    let target = t.db.create_note("复盘方法", "正文", NOW).unwrap();
    let b = t.db.create_note("乙", "提到复盘方法的一篇", NOW).unwrap();
    let other = t.db.create_note("另一篇", "完全无关", NOW).unwrap();
    assert_eq!(t.db.note_mentions(&target.id).unwrap().len(), 1);
    assert_eq!(t.db.mentions_cache_len(), 1);

    // 改一篇正文里没有「复盘方法」的笔记：目标缓存保留（§35，以前每次保存都整表清空再全库重扫）
    t.db.update_note(&other.id, "另一篇", "改过的无关正文", LATER)
        .unwrap();
    assert_eq!(t.db.mentions_cache_len(), 1, "无关笔记的保存不整表清空");
    // 改目标自己（标题不变）：「别人提到它」没变，自己的缓存照旧有效
    t.db.update_note(&target.id, "复盘方法", "正文改了", LATER)
        .unwrap();
    assert_eq!(t.db.mentions_cache_len(), 1, "标题不变的保存保留自己的缓存");
    assert_eq!(t.db.note_mentions(&target.id).unwrap().len(), 1);

    // 乙 原来就在清单里：它一保存，目标缓存失效，重扫后摘要跟着新正文走
    t.db.update_note(&b.id, "乙", "前面加了字，再提到复盘方法的一篇", LATER2)
        .unwrap();
    assert_eq!(t.db.mentions_cache_len(), 0);
    let m = t.db.note_mentions(&target.id).unwrap();
    assert_eq!(m.len(), 1);
    assert!(m[0].excerpt.contains("前面加了字"), "{}", m[0].excerpt);

    // 另一篇的新正文里出现了目标标题：目标缓存失效，重扫后多出它
    t.db.update_note(&other.id, "另一篇", "现在也提到复盘方法了", LATER2)
        .unwrap();
    assert_eq!(t.db.mentions_cache_len(), 0);
    let m2 = t.db.note_mentions(&target.id).unwrap();
    assert_eq!(m2.len(), 2);

    // 乙 去掉提及 → 重扫后消失；清单里只剩另一篇
    t.db.update_note(&b.id, "乙", "不再提", LATER2).unwrap();
    let m3 = t.db.note_mentions(&target.id).unwrap();
    assert_eq!(m3.len(), 1);
    assert_eq!(m3[0].note_id, other.id);
}

#[test]
fn tag_rename_cascades_to_descendant_tags() {
    let mut t = TestDb::new();
    let ai = t.db.tag_create("AI", NOW).unwrap();
    let hw = t.db.tag_create("AI/硬件", NOW).unwrap();
    let gpu = t.db.tag_create("AI/硬件/GPU", NOW).unwrap();
    let _other = t.db.tag_create("AIO", NOW).unwrap();
    let n = t.db.create_note("笔记", "正文", NOW).unwrap();
    t.db.note_tags_set(&n.id, &["AI/硬件".to_string()], NOW)
        .unwrap();

    t.db.tag_rename(&ai.id, "人工智能").unwrap();
    let ws = t.db.load_workspace().unwrap();
    let names: Vec<&str> = ws.tags.iter().map(|x| x.name.as_str()).collect();
    assert!(names.contains(&"人工智能"), "{names:?}");
    assert!(names.contains(&"人工智能/硬件"), "{names:?}");
    assert!(names.contains(&"人工智能/硬件/GPU"), "{names:?}");
    assert!(names.contains(&"AIO"), "按段前缀匹配：AIO 不受影响");
    assert!(!names.contains(&"AI"), "{names:?}");
    // 笔记上的标签跟着变（note_tags 引用 tag_id，名字在 tags 表里）
    let got = t.db.get_note(&n.id).unwrap().unwrap();
    assert_eq!(got.tags, vec!["人工智能/硬件".to_string()]);

    // 叶子改名不影响祖先
    t.db.tag_rename(&gpu.id, "人工智能/硬件/显卡").unwrap();
    let ws = t.db.load_workspace().unwrap();
    let names: Vec<&str> = ws.tags.iter().map(|x| x.name.as_str()).collect();
    assert!(names.contains(&"人工智能/硬件/显卡"), "{names:?}");
    assert!(names.contains(&"人工智能/硬件"), "{names:?}");

    // 改成已存在的名字（父标签）→ validation，且不改任何行
    let err = t.db.tag_rename(&hw.id, "人工智能").unwrap_err();
    assert_eq!(err.code(), "validation");
    let ws = t.db.load_workspace().unwrap();
    let names: Vec<&str> = ws.tags.iter().map(|x| x.name.as_str()).collect();
    assert!(names.contains(&"人工智能/硬件"), "{names:?}");

    // 同名冲突：改父标签时某个子标签的目标名已被占用 → validation，整体不变
    let lab = t.db.tag_create("实验", NOW).unwrap();
    let _child = t.db.tag_create("实验/甲", NOW).unwrap();
    let _taken = t.db.tag_create("新实验/甲", NOW).unwrap();
    let err = t.db.tag_rename(&lab.id, "新实验").unwrap_err();
    assert_eq!(err.code(), "validation");
    let ws = t.db.load_workspace().unwrap();
    let names: Vec<&str> = ws.tags.iter().map(|x| x.name.as_str()).collect();
    assert!(names.contains(&"实验"), "{names:?}");
    assert!(names.contains(&"实验/甲"), "{names:?}");

    // 改成原名：空转
    t.db.tag_rename(&ai.id, "人工智能").unwrap();
}

#[test]
fn schema_v3_database_migrates_to_v4_backfilling_link_index_without_footer_migration() {
    let tmp = TempDir::new();
    let path = tmp.db_path();
    let target_id: String;
    let source_id: String;
    {
        let mut db = Db::open(&path).unwrap();
        let target = db.create_note("甲", "正文", NOW).unwrap();
        let footer_like = "正文\n\n---\n*来自印象笔记 · 笔记本：工作 · 标签：甲*";
        let source = db
            .create_note(
                "乙",
                &format!("[甲](chronote-note://{})\n\n{footer_like}", target.id),
                NOW,
            )
            .unwrap();
        target_id = target.id.clone();
        source_id = source.id.clone();
    }
    // 模拟 v3 库：去掉 v4 新增的 note_links 表（索引随之消失），版本改回 3
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "DROP TABLE note_links;\nUPDATE meta SET value = '3' WHERE key = 'schema_version';",
        )
        .unwrap();
    }
    let db = Db::open(&path).unwrap();
    assert_eq!(db.schema_version().unwrap().as_deref(), Some("4"));
    let (incoming, _) = db.note_links_around(&target_id).unwrap();
    assert_eq!(incoming.len(), 1, "3 → 4 回填已有正文里的链接");
    assert_eq!(incoming[0].from_note_id, source_id);
    let src = db.get_note(&source_id).unwrap().unwrap();
    assert!(
        src.body.contains("来自印象笔记"),
        "v3 → v4 不重跑页脚迁移（正文保持原样）：{}",
        src.body
    );
}
