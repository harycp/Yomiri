# Reporting a security issue

Please send suspected vulnerabilities privately to **Hary Capri** at
[omegahary88@gmail.com](mailto:omegahary88@gmail.com?subject=Yomiri%20security%20report).
Use the subject **Yomiri security report**. Keep exploit details, private
library data and credentials out of public issues and pull requests.

## What to include

- The version or commit, operating system, and affected component.
- Whether you were reading locally, using a personal sync provider, browsing catalogs or downloading an update.
- The smallest steps that reproduce the issue, what happened, and who could be affected.
- A safe sample using invented data if one is needed. If the sample is sensitive,
  describe it first so we can arrange a suitable transfer method.

Do not attach live tokens, passwords, signing keys, vault backups, full logs
or private books. If a credential was exposed, revoke or rotate it through
its provider and share only a redacted description.

## Scope and coordination

Reports about the reader, document handling, local storage, sync drivers,
permission boundaries and release pipeline are welcome. Include the exact commit for
development builds. There is no separate long-term support branch at present.

The maintainer will review the report and coordinate validation and disclosure
with you. Please wait for that discussion before publishing technical details.
For ordinary rendering or usability issues, use the
[bug report form](https://github.com/harycp/Yomiri/issues/new?template=bug_report.yml).
