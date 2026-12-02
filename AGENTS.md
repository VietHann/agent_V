# Agent V — instructions for contributors and coding agents

Read docs/RELEASE_POLICY.md before changes.

- Default: implement, test, commit and push without changing Cargo.toml version or creating a tag or release.
- Record user-visible changes under CHANGELOG.md Unreleased. Combine related changes.
- Never publish just because CI passes. A release requires completed scope, acceptance evidence, accurate limitations, a dated changelog section and reviewed release notes.
- Do not use "stable", "fully integrated" or "complete" for capabilities not verified. Distinguish discovery from actual application integration, and CI from live desktop tests.
- Only a maintainer explicitly approving a release may authorize its version bump and the manual release workflow. Do not dispatch publishing on normal development requests.
- Do not rewrite, overwrite or delete existing published versions to repair changelog mistakes.
- Keep the local-only security boundary: no remote arbitrary shell, locked-screen capture or unrestricted executable plugins. Never expose tokens in diagnostics.
