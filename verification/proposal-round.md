# 提案轮验证（23252-proposal.md × 产物 × 证据）

逐条核对投标提案承诺，全部以仓库文件与 `evidence/` 实跑输出为准；冲突处以 AC 为准。

| 提案承诺 | 落地 | 证据 | 状态 |
| --- | --- | --- | --- |
| 选题：优化 Rust 1.85 异步运行时等待注册表 Cue 的多核登记、取消与热点 key 并发 wake_one | `instruction.md`、`environment/src/registry/mod.rs`、`solution/reference.patch` | `reference.json` 功能 25/25；`hidden.log` | 已兑现 |
| 公开 API：`Registry::new`、`register(&self,key:u64,waker:Waker)->Ticket`、`wake_one(&self,key:u64)->bool`、`cancel(&self,ticket:Ticket)->bool`；Ticket 不透明且 Copy | `environment/src/lib.rs`、`src/registry/mod.rs`；隐藏测试与候选测试只经公开 API | `reference.json` scope 10/10；`hidden.log` 五组通过 | 已兑现 |
| 起始实现正确但慢：单全局 Mutex、线性扫描自由槽表、每 key 等待队列、wake_one 锁内取 waker 后解锁调用 | `environment/src/registry/mod.rs`（starter） | `starter.json` functional 25/25；性能 ratio 1.00、性能 0/40、exit 1；`bench/rounds.csv` | 已兑现 |
| 参考解：按 key 哈希分片、槽页与空闲链、每 key 原子认领游标、generation + 原子状态 CAS、wake_one 无锁预占仅赢家调 waker、登记/取消仅短暂取本片锁、旧 generation 永不命中复用槽 | `solution/reference.patch` | `reference.json` 100 分、exit 0；load1 实测 6.34×、load2 实测 0.0117×；`hidden.log` g1–g5 全过 | 已兑现 |
| 隐藏契约五组：登记唤醒一一对应；cancel 与 wake_one 并发恰一胜；旧票跨复用无效；waker 重入 register/wake_one/cancel 不死锁；多 key 隔离 + 百万轮压力不重不丢 | `tests/hidden/zz_g1.rs`…`zz_g5.rs`、`zz_support/mod.rs` | `hidden.log`；`reference.json` functional 25/25 | 已兑现 |
| 总分 100：代码质量 25、性能 40、测试质量 15、修改范围 10、规范 10；90 分且无阻断才过 | `rubric/rubric.yaml`、`harness/src/main.rs` | `reference.json` 100；`starter.json` 45 | 已兑现 |
| 性能负载一：8 线程各独立 key 循环 register→wake_one，各 250,000 轮共 2,000,000 轮，waker 只加一原子计数，吞吐 ≥ starter 3.00× | `bench/cue_bench.rs` load1；`harness` 交替 7 轮取中位 | `evidence/bench/rounds.csv`；`reference.json` load1 ratio 6.3404 ≥ 3.00 | 已兑现 |
| 负载二：同 key 预登记 65,536 个等待者、各有独立标志，16 线程反复 wake_one 直到全部被认领，每个标志最终为 1，总耗时 ≤ starter 0.60× | `bench/cue_bench.rs` load2 | `reference.json` load2 ratio 0.0117 ≤ 0.60；`rounds.csv` | 已兑现 |
| 峰值 RSS ≤ 128 MiB | 每个 bench 进程读 /proc/self/status VmHWM；grader 断言 | `reference.json` load1 37584 KiB、load2 10312 KiB；`starter.json` 2308 / 8692 KiB | 已兑现 |
| 三错解：cancel 忽略 generation 只比槽号；wake_one 持锁调 waker；认领时缺失 WAITING→WOKEN 原子切换导致重复唤醒 | `tests/mutants/m1_stale_generation.patch`、`m2_waker_under_lock.patch`、`m3_lost_state_cas.patch` | `mutants.json`：隐藏组 m1→g3、m2→g4、m3→g2+g5；reference 的 tests/ 对三者均检出 | 已兑现 |
| `make eval` ARM=starter 功能过而性能闸门 exit 1；ARM=reference 全过 exit 0；ARM=candidate 配 CAND=补丁复跑 | `Makefile`、`harness/src/main.rs` | `evidence/eval-starter.console.log`（score 45、EXIT 2 由 make 报错传播，harness exit_code=1）、`evidence/eval-reference.console.log`（score 100、EXIT=0） | 已兑现 |
| 脚本写出 `evidence/starter.json`、`reference.json`、`bench/rounds.csv`、`mutants.json`、`build.log`，不手填 | `harness/src/main.rs` | 文件存在且均为评分器写出；见 `evidence/` | 已兑现 |
| 第三日离线至少一次主流强模型试做，限时 120 分钟，仅题面、starter 与公开 API，不附参考补丁；存模型版本、输入摘要、原始回答、补丁、逐条得分与复跑 | `evidence/model-trial/` | 该目录的 README、prompt、raw-answer、候选补丁与 candidate.json | 已兑现（详见该目录） |
| 来源与授权：名称/代码/测试/错解/文档/图均为新作；负载仅固定种子合成 key 与原子计数；代码与测试 MIT，题面与 Rubric CC BY 4.0；外部仅 Rust 1.85 官方工具链与 rust:1.85-bookworm；无外部 crate/付费素材/私有服务 | `licenses/MIT.txt`、`licenses/CC-BY-4.0.md`、`licenses/THIRD_PARTY.md`、`LICENSE`、`README.md` | 文件逐项核对；`environment/Cargo.lock` 只含 cue-waker 自身 | 已兑现 |
| 3 天内交付（截止 2026-12-31T10:04:53.446729），报价 96.70 不变 | 仓库与正文在本轮（2026-12-28）产出 | 交付正文、`REVIEW.md`、快照 round 20261228-181139 | 已兑现 |

未发现与 AC 冲突的提案项；实现与证据均按 AC 优先原则组织。
