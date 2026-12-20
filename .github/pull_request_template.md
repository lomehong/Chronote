## 改动说明

-

## 验证

- [ ] `cargo fmt --all --check`
- [ ] `cargo clippy --workspace --all-targets --jobs 2 -- -D warnings`
- [ ] `cargo test --workspace --jobs 2`
- [ ] `bash scripts/structure-guards.sh`
- [ ] `npm --prefix ui run check`
- [ ] `npm --prefix ui run build`
- [ ] 如涉及界面 / 验收项，已追加 `docs/reports/` 记录（未验项已注明）

## 红线自查

- [ ] 未引入 `unsafe`、非测试 `unwrap` / `expect`
- [ ] `ui/src` 未出现网络请求或 URL 字面量；网络调用仅在 Rust 后端且由用户配置触发
- [ ] 未提交真实个人数据、API Key、Token、备份文件或本机用户名路径
