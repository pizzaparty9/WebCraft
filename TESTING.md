# Test strategy and plan

## Rust conventions

Cargo provides the test runner; no separate test project or test framework is
needed. Unit tests are normally placed in a `#[cfg(test)] mod tests` beside
the code they exercise, where they can access private functions. The
application already has tests in modules including `dom`, `site`, `export`,
`feed`, and `preview`. Files in the root `tests` directory are integration
tests: each is compiled as a separate test crate and can use public APIs.
The initial `tests/engine.rs` exercises the `dw_engine` public API.

From the repository root:

```powershell
cargo test                    # application unit tests and integration tests
cargo test --test engine      # just the engine integration test target
cargo test --bin WebCraft     # just the application unit tests
cargo test dom::tests         # filter tests by name
```

The engine is a separate path dependency, not a Cargo workspace member. If
unit tests are added inside `engine/src`, run them separately with
`cargo test --manifest-path engine/Cargo.toml`; a root `cargo test` does not
run dependency unit tests. That command may generate a separate lockfile and
build output under `engine`.

Tests should be deterministic, run without opening a GUI or contacting a
service, and assert observable results rather than implementation details.
Use temporary, isolated directories for file operations and clean them up;
never use a real site, credentials, or external network services. Add fixtures
when inline examples become hard to understand. The C ABI uses a shared output
buffer, so tests of that boundary must serialize access rather than assuming
parallel calls are safe.

## Prioritized coverage

1. **Engine source integrity.** Expand `tests/engine.rs` with nested and
   repeated elements, malformed and incomplete HTML, comments, void elements,
   attributes, and Unicode before and inside elements. Check byte spans,
   parent/child links, selection, and parse-edit-reparse behavior. Cover text,
   attribute, insert, remove, duplicate, and style edits, including invalid
   node IDs and preservation of unrelated source.
2. **CSS, tokens, and search.** Cover CSS rule and property parsing, updates,
   multiple selectors and overrides; HTML/CSS/JS token ranges; search case
   sensitivity, empty input, line numbers, and Unicode byte offsets. Add
   regression tests for any discovered defects before changing behavior.
3. **Site and file operations.** Extend the existing `site` and `export`
   tests with isolated site trees, relative links, nested files, missing files,
   and error cases. Check that exported contents and destinations are correct
   and that operations do not touch files outside the fixture.
4. **Canvas and editing behavior.** Extend `dom` and `preview` tests for
   overlapping hit boxes, paint order, hidden ancestors, selection mapping,
   layout boundaries, and source synchronization. Test extracted pure logic
   with unit tests; avoid requiring a live window for routine runs.
5. **Application state and integrations.** Cover preferences and serialization
   defaults/round trips, input validation, and error handling. Isolate FTP, AI,
   and feed network interactions behind testable boundaries or local fakes;
   never require production servers or secrets. Add targeted UI/manual smoke
   checks for opening, editing, saving, previewing, and exporting a site.

For each change, run the focused test target first, then `cargo test` before
merging. When a bug is fixed, add a regression test that fails without the fix.
Once the suite is reliable, run `cargo test` in CI on supported platforms;
add coverage reporting only if it helps identify meaningful gaps.
