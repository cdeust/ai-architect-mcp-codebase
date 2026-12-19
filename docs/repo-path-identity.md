# Repository-relative graph keys
Cold indexing, warm discovery, and the manifest derive the same File key from
the native path. Directory IDs and containment edges use the same convention.
Windows separators become slashes, with no case folding. A literal backslash
in a Unix filename is not a separator and must not alias a nested path.

A graph records `repo_path_form=2` after a successful full index. An old
artifact does not record its writer OS, and its manifest was already POSIX
on Windows even when its graph was not. File and Directory IDs alone cannot
prove the absence of earlier orphaned symbol and call-site IDs. An index without the current form is never promoted or edited in
place by this migration. Form 1 from an earlier development candidate is
insufficient: it did not require a full rebuild. The current marker is an
internal format witness, not authentication or external attestation.
The standalone `resolve_graph` tool also refuses an incompatible path form
before rematerializing graph edges.

The upgrade is a one-time full reindex from source per retained local index.
Older graphs from Unix and Windows follow the same rule. Ephemeral runners
using an older artifact pay again until it is replaced with a marked artifact.
A new marked artifact can be reused; repeated refreshes still touch only
changed sources. Rollback is a full reindex with the previous version, not
reuse of a writable graph produced by the new version on Windows.

Before the executable probes, that job runs the two integration targets and
the two named handler tests selected by the `repo_path_form` binary-test
filter: the latter exercise artifact bootstrap and standalone resolution for
missing, old and current path forms.

The Windows Pipeline environment job uses the same freshly built executable
for the ordinary smoke, the portable cold/warm witness, and the pinned
JHipster compiler-HTTP witness. The last must print the exact 2/2 pair result,
with no extras and an unchanged graph and three sidecars. It uses two
separate MCP sessions and supplied compiler facts, not an Angular/Spring
build or routing proof.

Native Windows acceptance, on the exact candidate (no Linux cross-compile
substitution): the existing Windows build only compiles and smoke-tests. Run `cargo test --locked --test repo_path_identity` and
`cargo test --locked --test artifact_bootstrap` on a Windows runner using the
same dependency setup as the Windows build. The path test asserts cold and
warm equality after editing one nested Java source, one reparsed file, no old
call/method rows, zero reparses on a marked unchanged baseline, and refusal of older
graphs (absent form and form 1) whose File and Directory keys look canonical but whose symbol and
CallSite rows still contain old native keys. The
artifact suite reuses freshly exported marked artifacts. Run both on Unix too
to verify portable behavior. Separator emulation on Unix is not native Windows
acceptance.
