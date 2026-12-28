# Raw closing answer from the trial model

Model: DeepSeek V4.1 Flash (provider route opencode2738215720/deepseek-v4.1-flash)

完成状态：已完成，产物位于 `attempt-2`，临时基准/变异副本与 `target` 均已清理。

**改动文件**
- `src/registry/mod.rs`：4096 个按 key 哈希分片的 shard，每 shard 独立互斥、空闲槽表与按 key FIFO 队列；释放锁后才调用/丢弃 waker。
- `tests/contracts.rs`：新增 9 个公开 API 并发契约测试。
- `RESULT.md`：完整改动、命令、测试与性能记录。

`Cargo.toml`、`Cargo.lock`、`Dockerfile`、`src/lib.rs`、`tests/smoke.rs` 均与 starter 校验一致；crate 内仅修改 registry 并新增 contracts。

**验证结果**
- `cargo build --release`：通过。
- `cargo test --release`：11 个测试通过（9 个契约 + 2 个 smoke），0 失败；契约测试 0.74s。同一套 11 个测试在临时 starter 副本上全部通过。
- 错解验证：cancel 忽略 generation 使旧票复用测试失败；wake_one 持锁调用 waker 使重入测试在 3 秒超时后失败；第三类 load/store 双唤醒错解未构造同源变异实测。
- `cargo fmt --check`：exit 0；`cargo clippy --all-targets -- -D warnings`：通过。实际工具链 rustc 1.95.0。

**性能自测（本机 release，2 轮预热 + 5 轮中位数）**

| 负载 | starter | 候选 | 比值 |
| --- | ---: | ---: | ---: |
| Load 1（8 线程 × 250k register+wake） | 798.244 ms | 124.974 ms | 6.39x |
| Load 2（65,536 waiter，16 线程 wake_one） | 2991.959 ms | 49.736 ms | 0.0166x starter（约 60.2x 更快） |

**不确定项**
- 本地为 32 逻辑处理器，未在 4 CPU / 4 GiB 容器实测，也未采集 Peak RSS。
- 本机无 Rust 1.85 工具链，实际只用 1.95 编译验证。
- 空 key 的队列会保留以避免稳态反复分配；海量一次性 key 场景下元数据会增长；题面两项负载不受影响。
