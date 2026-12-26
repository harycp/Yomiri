# Yomiri roadmap

These are current priorities. Scope can change as readers test the app.
See the [changelog](CHANGELOG.md) for work already implemented.

## First public builds

- [x] Verify a published Windows x64 release with EXE and MSI installers.
- [ ] Build an Android ARM64 release APK from a reviewed revision.
- [ ] Set up Android release signing and test an update that preserves an existing library.
- [ ] Verify offline startup, import, reading position, annotations and backup recovery on both platforms.
- [ ] Review dependency advisories and document signing status and known limitations.
- [ ] Publish checksums, installation instructions and release notes alongside the downloads.

## Reading and portability

- [ ] Add regression samples for books with complex layouts, scanned pages and unusual fonts.
- [ ] Test reading position and highlights after changing typography or switching devices.
- [ ] Document recovery steps for interrupted sync and conflicting offline edits.

## Offline-first milestones

See the [Phase 4 validation report and device checklist](docs/PHASE_4.md) and the
[Phase 5 Windows and Android build results](docs/PHASE_5.md).

- [x] Retire the shared account and server workflow from the active workspace.
- [x] Add a searchable public catalog directory and manual in-app installer downloads.
- [x] Require session grants for optional network actions.
- [ ] Complete real-device offline traffic, permission revocation and installer upgrade checks.
- [ ] Test archive recovery after disk exhaustion and interruption across Windows and Android.
- [ ] Add signed Android distribution and evaluate Windows signing.
- [ ] Evaluate encrypted backups and paired local transfers without a central service.

If a particular reading workflow is missing, [describe it here](https://github.com/harycp/Yomiri/issues/new?template=feature_request.yml).
Include the device and file format so others can test the same workflow.
