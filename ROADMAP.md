# Yomiri roadmap

These are current priorities. Scope can change as readers test the app.
See the [changelog](CHANGELOG.md) for work already implemented.

## First public builds

- [ ] Verify a published Windows x64 release with EXE and MSI installers.
- [ ] Build an Android ARM64 release APK from a reviewed revision.
- [ ] Set up Android release signing and test an update that preserves an existing library.
- [ ] Verify offline startup, import, reading position, annotations and backup recovery on both platforms.
- [ ] Review dependency advisories and document signing status and known limitations.
- [ ] Publish checksums, installation instructions and release notes alongside the downloads.

## Reading and portability

- [ ] Add regression samples for books with complex layouts, scanned pages and unusual fonts.
- [ ] Test reading position and highlights after changing typography or switching devices.
- [ ] Document recovery steps for interrupted sync and conflicting offline edits.

## Optional Gateway

- [ ] Choose a hosting environment and verify email delivery and storage connectivity there.
- [ ] Rehearse a database upgrade and restore using a disposable copy with sample data.
- [ ] Document deployment and rollback using a specific container digest.

If a particular reading workflow is missing, [describe it here](https://github.com/harycp/Yomiri/issues/new?template=feature_request.yml).
Include the device and file format so others can test the same workflow.
