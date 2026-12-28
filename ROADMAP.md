# Yomiri roadmap

These are current priorities. Scope can change as readers test the app.
See the [changelog](CHANGELOG.md) for work already implemented.

## First public builds

- [x] Verify a published Windows x64 release with EXE and MSI installers.
- [x] Build and sign the Android ARM64 release APK for v0.2.0.
- [ ] Test an update that preserves an existing Android library.
- [ ] Verify offline startup, import, reading position, annotations and backup recovery on both platforms.
- [ ] Review dependency advisories and document signing status and known limitations.
- [x] Publish checksums, installation instructions and release notes alongside the downloads.

## Library discovery

- [x] Group local search results and save Smart shelf rules.
- [x] Add time-based reading choices, edition comparison, wishlist and serial downloads.
- [x] Import six curated BRIN PDFs in a disposable Windows library.
- [ ] Confirm the same imports on Android hardware and test signed upgrades from v0.4.1.
- [ ] Measure end-to-end search latency including rendering on both platforms.

## Your Reading Journey

- [x] Preserve reading history across rereads and distinguish reading time from listening and study.
- [x] Add a reading calendar, per-book timelines, goals, challenges and focus sessions.
- [x] Generate recap cards locally with optional book titles and covers.

## Reading and portability

- [ ] Add regression samples for books with complex layouts, scanned pages and unusual fonts.
- [ ] Test reading position and highlights after changing typography or switching devices.
- [ ] Document recovery steps for interrupted sync and conflicting offline edits.

## Offline-first milestones

See the [offline checklist](docs/OFFLINE_GUIDE.md) and
[Windows and Android release checks](docs/CI_CD.md).

- [x] Retire the shared account and server workflow from the active workspace.
- [x] Add a searchable public catalog directory and manual in-app installer downloads.
- [x] Enable public lookups by default and require session grants for private transfers.
- [ ] Complete real-device offline traffic, permission revocation and installer upgrade checks.
- [ ] Test archive recovery after disk exhaustion and interruption across Windows and Android.
- [x] Publish a [signed Android package](https://github.com/harycp/Yomiri/releases/tag/v0.2.0).
- [ ] Evaluate Windows signing.
- [ ] Evaluate encrypted backups and paired local transfers without a central service.

If a particular reading workflow is missing, [describe it here](https://github.com/harycp/Yomiri/issues/new?template=feature_request.yml).
Include the device and file format so others can test the same workflow.
