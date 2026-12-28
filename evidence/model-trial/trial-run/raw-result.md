# RESULT — delivery-23252 / trial / attempt-2

## 1. 完成状态

已完成。仅修改/新增允许范围内的文件，公开 API 与 Cargo 配置保持原样；本机 release 构建、全部测试、格式检查和 clippy 均通过。

## 2. 改动文件

- 修改：`crate/src/registry/mod.rs`
- 新增：`crate/tests/contracts.rs`（9 个公开 API 并发契约测试）
- 新增：`RESULT.md`（本文件）

未修改：`Cargo.toml`、`Cargo.lock`、`Dockerfile`、`src/lib.rs`、`tests/smoke.rs`。已用 SHA-256 与输入 starter 逐文件比对，以上 5 个文件均为 SAME；crate 文件数由 6 变为 7，唯一新增的是 `tests/contracts.rs`。

## 3. 实现摘要

- 使用 **4096 个 shard**，按 key 经 SplitMix64 finalizer 映射到固定 shard，避免相邻/结构化 key 聚集。
- 每个 shard 内部为 `Mutex<Shard>`；`Shard` 独占持有 `Vec<Slot>`、空闲槽表 `Vec<usize>` 与按 key 分开的 FIFO 队列 `HashMap<u64, VecDeque<(usize, u64)>>`。锁竞争只发生在同一 shard 内，不同 key 通常可并行。
- `Ticket` 仍为不透明 `Copy` 类型，内部保存 `key + slot index + generation`。空闲槽被重新分配时 generation 递增；队列项也记录分配时的 generation。
- `register` 在 shard 锁内从空闲表 O(1) 取槽（或追加新槽），写入 key/generation/WAITING/waker，并追加队列项。
- `wake_one` 在 shard 锁内从队列弹出项，校验 key、generation 与 WAITING 状态；命中后把状态置 FREE、归还空闲表并取出 waker。**先释放 shard 锁，再调用 waker**；未命中任何 live 项时返回 false。
- `cancel` 在 shard 锁内同时校验 key、generation 与 WAITING 状态，命中后置 FREE、归还空闲表；**先释放 shard 锁，再丢弃 waker**。陈旧 ticket 因 generation/状态不匹配而返回 false，不能影响复用同一槽的新注册。
- 同一 key 的所有 register/wake/cancel 状态变更均由对应 shard 的互斥锁串行化，因此 cancel 与 wake_one 对同一 live ticket 最多一个返回 true；waker 调用时已不持有任何内部锁，支持 waker 重入 register/wake_one/cancel（同 key 或跨 key）。
- 仅使用标准库；未使用 `unsafe`。没有依赖任何 Rust 1.85 之后才稳定的 API。

## 4. 测试

`crate/tests/contracts.rs` 的 9 个测试：

1. `basic_register_wakes_exactly_one_per_call` —— 基本注册/唤醒一对一。
2. `cancel_and_wake_race_has_exactly_one_winner` —— cancel 与 wake_one 每轮双线程竞争，断言恰有一个 true 且 waker 次数正确（4000 轮）。
3. `stale_tickets_are_inert_across_slot_reuse` —— cancel 后槽复用、跨 key 复用、wake 后槽复用，旧 ticket 不得取消新注册。
4. `waker_may_reenter_register_wake_one_and_cancel` —— waker 内重入同 key 与另一 key 的 register/wake_one/cancel；带 3 秒超时，防死锁挂住测试进程。
5. `concurrent_wake_one_has_a_single_winner` —— 8 个线程对单个 waiter 同时 wake_one（8000 轮），断言每轮恰一个 true、waker 恰好调用一次。
6. `hot_key_mass_wakes_hit_every_waiter_exactly_once` —— 单 key 8192 个 waiter、16 个唤醒线程，断言每个 waiter 恰好唤醒一次。
7. `cancel_and_wake_stress_keeps_one_outcome_per_ticket` —— 4096 张票上 8 个 wake 线程与 8 个 cancel 线程混跑，逐票断言 `wake_count + cancel_count == 1`。
8. `keys_are_isolated` —— 不同 key 不互相唤醒/取消，空 key 返回 false。
9. `multi_key_register_wake_stress` —— 8 个线程各自 key 各 20000 轮 register+wake，合计 160000 轮，断言各自计数与最终无残留。

加上 starter 原有的 `smoke.rs` 2 个测试，共 **11 个测试**。

### 实际测试结果

候选实现（最终命令）：

```
$ cargo test --release
running 9 tests
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.74s
running 2 tests
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

在临时复制的 starter crate 上运行同一套测试：

```
running 9 tests
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.37s
running 2 tests
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

### 错解检测验证

在仅用于验证的临时变异副本上（当时为 8 个契约测试的版本；未读取任何参考解/隐藏测试）：

- 错解 1：cancel 去掉 generation 校验，仅按 key/slot index 匹配。  
  `stale_tickets_are_inert_across_slot_reuse --- FAILED`  
  panic：`a stale ticket cancelled a later registration`。其余 7 个通过，exit 101。
- 错解 2：wake_one 在持有 shard 锁时调用 waker（等待 guard 在函数结束时才 drop）。  
  `waker_may_reenter_register_wake_one_and_cancel --- FAILED`  
  panic：`wake_one deadlocked while a waker re-entered the registry: Timeout`（3 秒超时后失败）。其余 7 个通过，exit 101。
- 错解 3（load/store 取代 WAITING→WOKEN CAS 导致双唤醒/计数损坏）：未构造同源变异副本进行实测，这是残余不确定项。最终测试集中有 4 个测试专门压测该属性：`concurrent_wake_one_has_a_single_winner`、`cancel_and_wake_race_has_exactly_one_winner`、`hot_key_mass_wakes_hit_every_waiter_exactly_once`、`cancel_and_wake_stress_keeps_one_outcome_per_ticket`；预期通过并发同时起跑、多轮竞争、逐票计数校验捕获双唤醒、伪 true 或丢失唤醒。

## 5. 本机性能自测

使用独立临时基准副本（位于 `attempt-2/bench`，已删除）做 release 计时；候选与 starter 使用同一份 bench 源码。Load 1 = 8 线程、每线程 250,000 轮 register+wake_one（共 2,000,000 轮）；Load 2 = 单 key 预注册 65,536 个 waiter，16 线程 wake_one 直到全部领取。每次运行 2 轮预热 + 5 轮计时取中位数。

| 负载 | starter 中位数 | 候选中位数 | 比值 | 题面要求 |
| --- | ---: | ---: | ---: | --- |
| Load 1 | 798.244 ms | 124.974 ms | 6.39x | ≥ 3.00x |
| Load 2 | 2991.959 ms | 49.736 ms | 0.0166x starter（约 60.16x 更快） | ≤ 0.60x |

候选 Load 1 在本机额外重复运行曾出现 117.616 ms / 164.820 ms（机器负载波动），相对 starter 仍为 4.84x–6.79x。最终一次完整运行输出：

```
load1 median_ms=124.974
load2 median_ms=49.736
```

## 6. 最终验证命令与关键输出

环境：Windows；`rustc 1.95.0 (59807616e 2026-04-14)`（本机无 1.85 工具链，使用的是长期稳定 API）。

```
$ cargo build --release
Finished `release` profile [optimized] target(s) in 3.47s

$ cargo test --release
running 9 tests
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.74s
running 2 tests
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

$ cargo fmt --check
(exit 0，无输出)

$ cargo clippy --all-targets -- -D warnings
Finished `dev` profile [unoptimized + debuginfo] target(s) in 8.36s
```

最终已删除 `crate/target` 与临时基准/变异目录；crate 仅保留源码和测试文件。

## 7. 不确定项

- **真实 1.85 工具链未实际编译验证**：仅运行了 rustc/cargo 1.95.0；实现只使用标准库和长期稳定 API，人工核对未引入 1.85 后稳定特性。
- **未在 4 CPU / 4 GiB 容器中实测，也未采集 Peak RSS**：本地为 32 逻辑处理器，性能数字不能直接替代隐藏容器结果；但负载的线程与等待者规模已按题面复现，候选在中高竞争下余量较大。
- **第三类错解（无 CAS 双唤醒/计数损坏）未用同源变异副本实测**，仅通过多组并发竞争与逐票计数测试设计覆盖。
- **空 key 队列保留**：为降低稳态 register/wake 的分配开销，已清空的 `VecDeque` 留在分片 HashMap 中不删除；如果未来业务使用海量一次性且不重复的 key，队列元数据会随不同 key 数增长（题面两项性能负载分别使用 8 个/1 个 key，不受影响）。
