# 需求轮验证（REQUIREMENT.md × 产物 × 证据）

- 订单：pid 23252，[客户代发] B6 Performance Optimization·并发运行时·专家·#14239（平台托管 $117）；托管 9670 分；返修 0/3；delivery_channel=platform_only；repo_visibility=public；仓库取用 none。
- 本轮快照：round 20261228-181139，scannedAt 2026-12-28T10:19:33.149Z，source=central-feed；交付截止 2026-12-31T10:04:53.446729。
- 本记录只读本轮快照与本地工作目录，不改云端状态。

## AC1 一道完整的「并发运行时·Performance Optimization」题：任务、环境、参考解、Rubric、Blocking Criteria 齐全

| 要素 | 产物 | 证据 |
| --- | --- | --- |
| 任务 | `instruction.md`：背景、冻结 API、5 条并发语义、环境与限制、评分与阻断规则、三类错解、自测命令 | 文件本身；`README.md` 的 The task 一节 |
| 环境 | `environment/Dockerfile`（rust:1.85-bookworm + rustup component add rustfmt clippy，构建时离线可用）、`environment/Cargo.toml`、`Cargo.lock`、`src/lib.rs`、`src/registry/mod.rs`、`tests/smoke.rs` | `verification/clean-environment.log`：release 构建、2 个 starter 冒烟测试、fmt、clippy、harness 构建的 EXIT 码；`evidence/build.log` |
| 参考解 | `solution/reference.patch`（对 starter 的 git apply 补丁：256 分片、槽页 + 带 generation 的无锁空闲链、每 key 原子认领游标、每槽 tagged state CAS、锁外 waker）；`solution/solve.sh` | `evidence/reference.json`：功能 25/25、性能 40/40、测试质量 15/15、范围 10/10、规范 10/10；`evidence/build.log` 中 fmt/clippy 零诊断 |
| Rubric | `rubric/rubric.yaml`：5 大类 100 分、每项对应可执行检查、通过线 90 且无阻断、starter=45 与 reference=100 的记分卡 | 评分器 `harness/src/main.rs` 逐项计算并写出 JSON |
| Blocking Criteria | `rubric/blocking.yaml`：11 类阻断标记、触发条件与检测位置 | 隐藏测试在违例时打印 `BLOCKING:<code>` 并失败；`evidence/reference.json` 的 `blocking` 为空；`evidence/mutants.json` 显示 m1→g3、m2→g4、m3→g2+g5 触发对应标记 |

结论：齐全。

## AC2 Rubric 准确可执行，覆盖代码质量、测试质量、修改范围、代码规范

| 评分项 | 分值 | 可执行检查 | 实跑证据 |
| --- | --- | --- | --- |
| 代码质量 | 25 | `tests/hidden/zz_g1.rs`…`zz_g5.rs` 五组，每组 5 分 | `evidence/hidden.log`；`reference.json` functional 25/25、`starter.json` functional 25/25 |
| 性能 | 40 | load1 8 线程 × 250,000 轮（2,000,000 轮）register+wake_one 吞吐 ≥ starter 中位 3.00×（20 分）；load2 同 key 65,536 等待者、16 线程 wake_one 总耗时 ≤ starter 中位 0.60×（20 分）；2 轮预热 + 7 轮交替取中位；RSS ≤ 128 MiB | `evidence/bench/rounds.csv` 原始 7 轮数据；`evidence/reference.json` 与 `evidence/starter.json` 的 `performance` 段 |
| 测试质量 | 15 | 候选 `tests/` 在 starter 全过（前提），三份错解各被检出 5 分；错解为 reference + `tests/mutants/*.patch` | `evidence/quality.log`（starter 上 8 个测试全过；三份错解各至少 1 个测试失败）；`evidence/mutants.json` |
| 修改范围 | 10 | 与 `environment/` 逐文件比对，只允许 `src/registry/**` 与 `tests/**` 不同 | `evidence/reference.json` 的 `scope.ok=true`；starter 同样为 true |
| 代码规范 | 10 | `cargo fmt --check` 5 分 + `cargo clippy --all-targets -- -D warnings` 5 分 | `evidence/build.log` 中两条命令 success；`starter.json`/`reference.json` 的 `code_style` 均 10/10 |
| 通过规则 | — | 总分 ≥ 90 且 blocking 为空才 exit 0 | starter：45 分、exit 1（功能过而性能闸门失败）；reference：100 分、exit 0 |

另覆盖：AC2 要求的“覆盖代码质量、测试质量、修改范围、代码规范”均已落入 rubric 与脚本，非文字承诺。

结论：准确且可执行，已在 4 CPU / 4 GiB / 断网容器中实跑。

## AC3 附至少一个主流强模型试做结果

见 `evidence/model-trial/README.md`（模型版本、输入摘要、prompt、原始回答、补丁、逐项得分、复跑日志）。盲测说明：试做代理只被允许读取 `instruction.md` 与 starter crate，未附参考补丁、隐藏测试、mutant 或 rubric 之外的证据，并在约 120 分钟限时内交付。

结论：见该目录（交付时已包含至少一份完整试做记录）。

## AC4 附来源与授权说明

| 要求 | 产物 |
| --- | --- |
| 素材/代码/成品来源可追溯 | `README.md` 的 Licensing and provenance；`licenses/THIRD_PARTY.md` 列明仅使用 Rust 1.85 工具链与 `rust:1.85-bookworm` 镜像，无外部 crate |
| 授权覆盖 AI 训练、评测与改写加工 | `licenses/CC-BY-4.0.md` 明确允许训练、评测、修改、再分发；`licenses/MIT.txt` 允许使用、修改、再分发 |
| 无真实生产数据、凭证、隐私、无权第三方内容 | 负载仅含合成 key、AtomicUsize 计数与 AtomicBool 标志（`bench/cue_bench.rs`）；仓库扫描见交付复核记录；所有名称、代码、测试、错解、文档均为新作 |
| 开源或购买素材附来源与许可证 | `licenses/THIRD_PARTY.md` 逐项列出工具链/镜像/基础包的来源与许可证；无购买素材、无私有服务 |

结论：来源与授权说明齐全。

## 交付正文与仓库映射

- 交付正文：`delivery/solutions/IronForge/23252-v1.md`（字符数由命令实测，见 REVIEW.md）。
- 仓库 URL、`assets[]`、匿名访问实测、draft 自检结果：见 `REVIEW.md`。
- 本文件只记录需求轮核对；提案轮核对见 `proposal-round.md`。
