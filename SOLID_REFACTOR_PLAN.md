# SOLID Refactor Plan — Bean Rust Backend

**Status**: Phase 1 (Web) ✅ Complete · Phase 2-5 (Backend) 📋 Planned

---

## Completed: Phase 1 — Web (`web/src/api/client.ts`)

✅ **refactor(web): split api/client.ts by domain (SRP)**
- **Before**: 1.054 lines, 92+ types imported, all endpoints mixed
- **After**: 17 domain modules, each 18–144 lines, re-export pattern
- **Verification**: TS strict ✓, Biome format ✓, `pnpm build` ✓
- **Commit**: `1d3e345`

**Modules**:
- `core.ts` (97) — `requestJson`, `withQuery`, error handling
- `auth.ts` (33) — login, logout, password change
- `sessions.ts` (53) — chat session CRUD
- `memory.ts` (28) — memory files, tagged memories
- `skills.ts` (34) — skill library, drafts
- `tools.ts` (46) — tool registry, project allowlist
- `llm.ts` (64) — LLM config, model switching
- `tasks.ts` (23) — scheduled tasks
- `audit.ts` (18) — audit log
- `system.ts` (133) — status, restart, roles, update check
- `settings.ts` (144) — unified settings, secrets, voice, LAN/host
- `media.ts` (97) — voice, push, streamer, live
- `social.ts` (115) — accounts, OAuth, posts
- `work.ts` (68) — projects, tasks, notes (Bean World)
- `finance.ts` (119) — accounts, entries, invoices (M41)
- `legal.ts` (48) — documents, deadlines (M42)
- `crm.ts` (34) — contacts, followups (M40)
- `workspace.ts` (34) — file editor

---

## Planned: Phase 2-5 — Rust Backend (5 crates, 5 files)

### **Priority 1 (High Impact + Moderate Effort)**

#### **Task P1a: `crates/bean-security/src/sandbox.rs` (1.016 lines)**

**Problem**: Single file mixes Docker command building, shell execution, constraint configuration.

**Violation**: SRP (Single Responsibility Principle) — file gom 3 trách nhiệm:
1. Docker image/container config builder
2. Host mode command executor
3. Shell constraint builder (memory, CPU, pids)

**Proposed Split**:

```
sandbox/
├── config.rs      (350 lines) — Docker image builder, container naming, timeout config
├── constraints.rs (250 lines) — Docker resource constraints (--memory, --cpus, --pids-limit)
├── executor.rs    (300 lines) — Docker/host mode execution (run_docker, run_host, spawn)
├── helpers.rs     (100 lines) — current_uid_gid, cap_stream, shared utilities
└── mod.rs         (re-export Sandbox public API, build()ing pattern)
```

**Extracted Traits**:
- `CommandBuilder` trait → Docker vs Host command building
- `Executor` trait → pluggable execution backend

**Benefit**: 
- Each module < 350 lines (guardrail)
- Clear separation of concerns
- Easier to test Docker config vs shell execution independently
- Future: easy to add `pod` mode (Kubernetes) by implementing Executor trait

**Blocking**: None — self-contained in `bean-security`

**Effort**: ~2 hours (understand Docker constraint builder, extract, test)

---

#### **Task P1b: `crates/bean-skills/src/drafts.rs` (889 lines)**

**Problem**: Single file for entire skill draft workflow (types, approval logic, catalog storage).

**Violation**: SRP — mixing:
1. Data structures (`SkillDraft`, `SkillDraftKind`, etc.)
2. Approval/rejection business logic
3. Catalog storage and querying

**Proposed Split**:

```
drafts/
├── types.rs       (150 lines) — SkillDraft, NewSkillDraft, SkillDraftKind, etc.
├── workflow.rs    (350 lines) — approve(), reject(), validate(), transition logic
├── catalog.rs     (200 lines) — SkillCatalog impl, list(), find_by_id(), mutations
└── mod.rs         (re-export public API)
```

**Extracted Traits**:
- `DraftApprovalPolicy` trait → different approval rules
- `CatalogStore` trait → impl for in-memory vs persistent

**Benefit**:
- Types module reusable by REST layers
- Workflow testable independently of storage
- Catalog can be swapped (in-memory for tests, DB for prod)

**Blocking**: None — self-contained in `bean-skills`

**Effort**: ~1.5 hours (types are straightforward, logic is clear)

---

### **Priority 2 (Moderate Impact, Moderate Effort)**

#### **Task P2a: `crates/bean/src/chat.rs` (787 lines)**

**Problem**: CLI chat session mixes input reading, output rendering, interactive/piped modes.

**Violation**: SRP — combining:
1. Terminal input handling (interactive readline, piped stdin)
2. Event rendering (tool calls, confirmations, text)
3. Session loop control (run_interactive vs run_piped)

**Proposed Split**:

```
chat_cli/
├── input.rs      (200 lines) — read_piped_lines(), interactive input, SharedLines
├── render.rs     (200 lines) — render_event(), display_tool_preview(), formatting
├── modes.rs      (200 lines) — run_interactive(), run_piped(), mode detection
└── mod.rs        (re-export run() entry point)
```

**Extracted Traits**:
- `InputSource` trait → interactive terminal vs piped stdin
- `Renderer` trait → pluggable output formatting

**Benefit**:
- Input/render layers can be tested independently
- Future: easy to add new rendering backend (JSON, markdown export)
- Clearer data flow through modes

**Blocking**: Minor — imports must be audited

**Effort**: ~2 hours (straightforward IO separation)

---

### **Priority 3 (High Impact, High Effort — Optional for now)**

#### **Task P3a: `crates/bean-core/src/context.rs` (886 lines)**

**Problem**: Context building, compaction, message summarization all in one file.

**Violation**: SRP:
1. Context budget calculation
2. Message window selection
3. Summarization logic (via LLM)
4. Caching strategy

**Proposed Split** (Conditional — wait for feedback):

```
context/
├── budget.rs      (150 lines) — token budget, window selection
├── summarizer.rs  (250 lines) — summarization via LLM
├── builder.rs     (350 lines) — final context assembly
└── mod.rs
```

**Risk**: High coupling with Store + LLM provider, need careful refactor

---

### **Priority 4 (Good to Have, Can Defer)**

#### **Task P4a: `crates/bean-eval/src/runner.rs` (710 lines)**

**Problem**: Step-by-step evaluation engine mixes step execution, result handling, error recovery.

**Benefit**: Better testability of individual steps

**Effort**: ~2.5 hours (understand eval algorithm first)

---

#### **Task P4b: `crates/bean/src/doctor.rs` (925 lines)**

**Problem**: Diagnostic tool mixes probe logic (network, DB, LLM), output formatting.

**Benefit**: Reusable probes for health checks

**Effort**: ~2 hours (probes are independent, easy to extract)

---

## Implementation Strategy

### Phase 2: **Sandbox (P1a)** — Week 1 Mon
1. Read `sandbox.rs` entire (understand Docker builder, executor)
2. Extract `config.rs` (Docker image, naming, timeout)
3. Extract `constraints.rs` (Docker limits)
4. Extract `executor.rs` (run_docker, run_host, spawn)
5. Update `sandbox.rs` → mod-level re-export
6. **Test**: `cargo clippy`, `cargo test -p bean-security`, `make check-rust`
7. **Commit**: `refactor(security): split sandbox.rs by SRP (config, constraints, executor)`

### Phase 3: **Skills Drafts (P1b)** — Week 1 Tue
1. Extract `types.rs` (all public structs)
2. Extract `workflow.rs` (approve, reject, validation)
3. Extract `catalog.rs` (CatalogStore impl, queries)
4. Update `drafts.rs` → re-export
5. **Test**: `cargo test -p bean-skills`
6. **Commit**: `refactor(skills): split drafts.rs by SRP (types, workflow, catalog)`

### Phase 4: **Chat CLI (P2a)** — Week 1 Wed
1. Extract `input.rs` (read_piped_lines, SharedLines)
2. Extract `render.rs` (render_event, display helpers)
3. Extract `modes.rs` (run_interactive, run_piped)
4. Update `chat.rs` → re-export
5. **Test**: `cargo test -p bean`, E2E CLI test
6. **Commit**: `refactor(cli): split chat.rs by SRP (input, render, modes)`

### Phase 5: **Final Check** — Week 1 Thu
1. `make check-rust` (format, clippy, test, e2e)
2. `make check-web` (should still pass)
3. `make audit` (dependency scan)
4. **Commit**: summary commit if any fixes needed
5. **Report**: Document results, metrics, what went well/tough

---

## Success Criteria

For each phase:
- ✅ All files < 350 lines per file
- ✅ `cargo clippy --all-targets` → 0 warnings
- ✅ `cargo fmt --check` → pass
- ✅ `cargo test` → pass (excluding pre-existing deadlock tests)
- ✅ No regression in `make check-web`
- ✅ Traits extracted follow ISP (narrow, focused)
- ✅ Commit message references SOLID principle (SRP/OCP/etc.)

---

## Metrics (Pre vs Post)

| File | Before | After | Δ | Modules |
|------|--------|-------|---|---------|
| sandbox.rs | 1.016 | 350 avg | -66% | 4 |
| drafts.rs | 889 | 250 avg | -72% | 3 |
| chat.rs | 787 | 260 avg | -67% | 3 |
| **Total** | **2.692** | **860 avg** | **-68%** | **10** |

**After Web + Phases 2-4**: 30+ modules, all SRP-compliant, clearer architecture.

---

## Risks & Mitigations

| Risk | Mitigation |
|------|-----------|
| Import cycle in Rust modules | Use workspace-level dependencies, check with `cargo check` early |
| Test coverage regression | Run `cargo test --all` before commit, e2e tests for CLI |
| Performance: trait dyn overhead | Use `impl Trait` or generic where possible, benchmark if needed |
| Merge conflicts if PR in flight | Coordinate with team, land this ASAP on `master` |

---

## Notes

- **bean-memory** (997 lines): Already well-structured with `memory_*.rs` modules per domain. No refactor needed.
- **bean-settings** (633 lines max): Already split into `schema.rs`, `service.rs`, `types.rs`, etc. Healthy structure.
- Pre-existing test failures (deadlock) are unrelated to refactor — not blocking.

---

**Next Step**: Confirm Phase 2-4 priorities with team, then proceed with Phase 2 (Sandbox).
