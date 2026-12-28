---
name: release-notes
description: Turn the latest changes into short release notes.
disable-model-invocation: true
---
Draft release notes in the language of the request. Use the supplied changes,
diff or changelog. If there is no evidence for the release scope, ask for it.

Group user-visible changes under Added, Improved and Fixed. Omit empty sections.
Start each bullet with what the user can now do. Mention required migration
steps if documented. Exclude secrets, internal paths and unverified promises.
Do not invent a version, date or deployment status. Return the draft only.
