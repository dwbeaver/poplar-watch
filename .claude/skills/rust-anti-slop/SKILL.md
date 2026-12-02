---
name: rust-anti-slop
description: Rules for writing and reviewing Rust so it reads as idiomatic, evidence-backed Rust instead of AI slop. Use before writing, refactoring or reviewing any Rust code (.rs files, Cargo.toml), and when setting up lints for a Rust project.
---

# Rust anti-slop

Slop is code that compiles and runs but carries no evidence that it is right: types
erased and asserted back, `unsafe` with no stated reason, errors thrown away, names that
say nothing, tests that restate the implementation.

These rules adapt [dmmulroy/anti-slop](https://github.com/dmmulroy/anti-slop) (TypeScript
lint rules) to Rust and borrow from the
[Microsoft Pragmatic Rust Guidelines](https://microsoft.github.io/rust-guidelines).

There are two layers. Lints enforce what a tool can check. This file covers what a tool
cannot.

## The gate

Run all three before calling any Rust change finished, and report the real output:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

- Fix the code, not the gate. Do not relax a lint in `Cargo.toml` to get a clean run.
- A lint that is wrong for one item is overridden on that item with
  `#[expect(clippy::name, reason = "why this case is fine")]`. Never `#[allow]`: `expect`
  warns once the override is no longer needed.
- The lint set lives in `[lints]` in `Cargo.toml`. For a new project, copy
  [references/lints.toml](references/lints.toml).

## 1. Keep type evidence

Rust's types are the evidence. Do not erase them and assert them back.

| Do not | Do |
| --- | --- |
| Pass `*mut c_void`, `isize` handles, `Box<dyn Any>` or `serde_json::Value` through the program | Convert at the boundary into a named type, once |
| Chain casts: `x as *mut T as isize`, `n as usize as u32` | `From`/`TryFrom`, `.cast::<T>()`, `ptr::from_ref`, `ptr::from_mut` |
| Use `as` where the value can truncate or change sign | `try_from` and handle the failure, or keep `as` with a comment stating why the value fits |
| Model a known set of states with `bool` flags, integers or strings | An `enum`, matched exhaustively. No `_ =>` arm on your own enums |
| Use `0`, `-1` or `""` to mean "absent" | `Option<T>` |
| Use `HashMap<String, _>` for data whose fields you know | A `struct` |
| Reach for `transmute` or a macro to get around the type system | A typed API. `transmute` only inside a documented, sound abstraction |
| Wrap a primitive that has rules (a percentage, a pixel size) in nothing | A newtype whose constructor enforces the rule |

## 2. `unsafe` is confined and justified

- `unsafe` has three valid reasons: FFI and platform calls, a measured performance need, or
  a new sound abstraction. Shortening safe code is not one of them.
- Put all FFI in one module tree (for example `platform/`). It exposes safe functions and
  owning types. Code outside it contains no `unsafe`.
- One unsafe operation per `unsafe` block. Never wrap a whole function body.
- Every block has a `// SAFETY:` comment naming the specific invariant that holds here:
  who owns the pointer, why it is valid and aligned, why nothing else aliases it.
  "This is safe" is not a justification.
- Every OS resource is owned by a type that releases it in `Drop`. No struct of raw
  pointers with one hand-written cleanup function.
- Safe code must not be able to cause undefined behavior through your API. Be explicit
  about re-entrancy: a callback such as a window procedure can run again while an earlier
  call is still on the stack, so it must never hold `&mut` to shared state across a call
  that can dispatch messages.

## 3. Errors carry information

- No `unwrap()`, `expect()` or `panic!` in production paths. A panic means a bug was
  detected, not that an operation failed.
- Fallible functions return `Result` with an error `enum` (or `anyhow` in the binary's top
  level). Propagate with `?`.
- Do not discard a `Result` with `let _ =`. Handle it, or state on that line why ignoring
  it is correct.
- When a failure is recoverable by falling back to a default, the user must be able to find
  out that the fallback happened.

## 4. Readable spacing

Group statements into paragraphs, the way prose is grouped. `rustfmt` does not do this and
no lint checks it, so it is reviewed by hand.

Put a blank line:

- between top-level items, and between methods in an `impl`
- before and after a binding or statement that spans several lines
- before `if`, `match`, `for`, `while`, `loop` and before `return` or a final expression,
  when something precedes them in the block
- after a block that is followed by more code

Keep together, with no blank line: a run of single-line `let` bindings that set up one
thing, `use` lines of one group, and a comment with the line it describes.

```rust
// Slop: one undifferentiated block
let (idle, total) = cpu_times();
let idle_delta = idle - self.previous.idle;
let total_delta = total - self.previous.total;
self.previous = CpuTimes { idle, total };
if total_delta == 0 {
    return Usage::ZERO;
}
let busy = 1.0 - idle_delta as f32 / total_delta as f32;
Usage::from_fraction(busy)
```

```rust
// Paragraphs: read the counters, guard, compute
let (idle, total) = cpu_times();
let idle_delta = idle - self.previous.idle;
let total_delta = total - self.previous.total;
self.previous = CpuTimes { idle, total };

if total_delta == 0 {
    return Usage::ZERO;
}

let busy = 1.0 - idle_delta as f32 / total_delta as f32;

Usage::from_fraction(busy)
```

A function that needs more than about five paragraphs is doing several jobs. Split it.

## 5. Names

- No weasel words that add nothing: `Manager`, `Service`, `Helper`, `Handler`, `Util`,
  `Data`, `Info`, and no `utils.rs` or `helpers.rs`. Name the thing by what it is or does.
- No type or shape in the name: not `config_struct`, `snapshot_data`, `points_vec`.
- Follow the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/checklist.html):
  `as_` / `to_` / `into_` by cost, no `get_` prefix on getters, constructors are `new`.
- Named constants for magic values, with a doc comment that says why that value and what
  breaks if it changes.

## 6. Structure

- Rust code solves Rust problems. Do not port class hierarchies, managers, factories or
  getter/setter pairs from other languages.
- Prefer a concrete type over a generic, and a generic over `dyn Trait`. No trait with a
  single implementation, no builder for a struct with three fields.
- `main.rs` only starts the program and reports a fatal error. Logic lives in modules.
- Split by responsibility. Pure logic (parsing, arithmetic, layout, state machines) stays
  free of platform types so it can be tested directly.
- One path to each item. No re-exports that leave an old path alive after a refactor.
- Module files are `foo.rs` plus `foo/`, not `foo/mod.rs`.
- `pub` only where another module needs it. Remove code that is no longer reachable
  instead of silencing the warning.

## 7. Tests

- Test observable behavior of pure logic through its real interface. Do not add mocking
  frameworks or `#[cfg(test)]` branches inside production functions; if something is hard
  to test, the seam is in the wrong place.
- A test must be able to fail for a reason other than someone editing the test. Do not
  assert a constant equals itself or recompute the expected value with the same formula
  as the code under test.

## 8. Comments and docs

- A comment says what the code cannot: why, a constraint, a trap. It does not narrate the
  next line.
- Every module starts with a `//!` line saying what it owns.
- Document the end state. No design journal, no "we chose X over Y" essays, no list of
  rules that were followed.

## Review checklist

Reject a change that has any of these:

1. an `unsafe` block without a specific `// SAFETY:` reason, or one covering many operations
2. chained `as`, or an `as` that can lose data with no stated reason
3. `unwrap`, `expect`, or a `let _ =` that hides a failure
4. a `_ =>` arm on an enum the crate owns
5. a sentinel value where `Option` belongs
6. `.clone()` or `.collect()` added only to quiet the borrow checker
7. a name containing a weasel word or its own type
8. a trait, generic or builder with one user
9. a wall of statements with no paragraph breaks, or a function with too many paragraphs
10. `#[allow(...)]`, or an `#[expect]` without a reason
11. a test that cannot fail
12. code, constants or dependencies left behind from a removed feature
