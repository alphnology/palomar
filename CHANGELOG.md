# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.4](https://github.com/alphnology/palomar/compare/v0.1.3...v0.1.4) - 2026-12-30

### Added

- *(messages)* add isolated marketing preference fixtures ([#87](https://github.com/alphnology/palomar/pull/87))
- *(messages)* preview local portfolio recipient allowances ([#88](https://github.com/alphnology/palomar/pull/88))
- *(accounts)* preview recipient identity migration impact ([#86](https://github.com/alphnology/palomar/pull/86))
- *(templates)* summarize retained delivery observations ([#85](https://github.com/alphnology/palomar/pull/85))
- *(onboarding)* exchange local signup codes for scoped tokens ([#84](https://github.com/alphnology/palomar/pull/84))
- *(accounts)* add local coexistence lifecycle fixtures ([#83](https://github.com/alphnology/palomar/pull/83))
- *(pricing)* add validated service accounting snapshots ([#77](https://github.com/alphnology/palomar/pull/77))
- *(tooling)* inspect pricing status capture sequences ([#76](https://github.com/alphnology/palomar/pull/76))

### Fixed

- *(templates)* validate booking URL hosts and ports ([#81](https://github.com/alphnology/palomar/pull/81))
- *(webhook)* reject empty app subscription callbacks ([#78](https://github.com/alphnology/palomar/pull/78))

### Other

- *(phone)* cover visibility write atomicity ([#80](https://github.com/alphnology/palomar/pull/80))
- *(flows)* isolate endpoint field-name controls ([#82](https://github.com/alphnology/palomar/pull/82))

## [0.1.3](https://github.com/alphnology/palomar/compare/v0.1.2...v0.1.3) - 2026-12-24

### Added

- *(release)* add verified cross-platform installers
- *(webhook)* add template component notification samples
- *(webhook)* add template category notification samples ([#70](https://github.com/alphnology/palomar/pull/70))
- *(webhook)* add template quality notification sample ([#69](https://github.com/alphnology/palomar/pull/69))
- *(webhook)* add deferred portfolio limit alert sample ([#68](https://github.com/alphnology/palomar/pull/68))
- *(webhook)* add account review notification samples ([#67](https://github.com/alphnology/palomar/pull/67))
- *(webhook)* add business-app history sync samples ([#65](https://github.com/alphnology/palomar/pull/65))
- *(webhook)* add business-app contact sync samples ([#64](https://github.com/alphnology/palomar/pull/64))
- *(webhook)* add business-app message echo samples ([#63](https://github.com/alphnology/palomar/pull/63))
- *(messages)* persist monthly service delivery observations ([#61](https://github.com/alphnology/palomar/pull/61))
- *(messages)* persist portfolio delivery observations ([#60](https://github.com/alphnology/palomar/pull/60))
- *(webhook)* add marketing preference test samples ([#59](https://github.com/alphnology/palomar/pull/59))
- *(sdk)* add terminal customer simulator
- *(ui)* send appointment templates from the portal
- *(simulator)* add audio recording and preview
- *(diagnostics)* summarize retained local traffic
- *(messages)* model portfolio messaging allowances ([#49](https://github.com/alphnology/palomar/pull/49))
- *(messages)* model marketing preference transitions ([#48](https://github.com/alphnology/palomar/pull/48))
- *(accounts)* model coexistence onboarding and sync lifecycle ([#47](https://github.com/alphnology/palomar/pull/47))
- *(core)* add signup grant models and session event previews ([#46](https://github.com/alphnology/palomar/pull/46))
- *(persistence)* add portable synthetic reproduction bundles ([#45](https://github.com/alphnology/palomar/pull/45))

### Fixed

- *(templates)* reject unsupported library inputs before writes
- *(distribution)* publish version and latest image tags ([#41](https://github.com/alphnology/palomar/pull/41))

### Other

- validate macOS on ARM and Rosetta ([#75](https://github.com/alphnology/palomar/pull/75))
- *(scheduler)* isolate deadline ordering from wall-clock load
- *(ui)* use a silent sink for browser recorder fixtures
- clarify the domain dependency boundary ([#66](https://github.com/alphnology/palomar/pull/66))
- *(webhook)* document pricing status placement evidence ([#62](https://github.com/alphnology/palomar/pull/62))
- clarify platform support and parity boundaries
- *(calls)* verify synthetic audio between local peers
- *(messages)* record message history compatibility boundaries
- *(persistence)* bound checkpoint media verification memory
- *(readme)* lead quick start with released installations ([#43](https://github.com/alphnology/palomar/pull/43))
- skip full validation for documentation-only changes ([#44](https://github.com/alphnology/palomar/pull/44))

## [0.1.2](https://github.com/alphnology/palomar/compare/v0.1.1...v0.1.2) - 2026-12-18

### Added

- *(distribution)* publish containers and Homebrew updates ([#40](https://github.com/alphnology/palomar/pull/40))
- *(core)* add identity checks and domain foundations ([#39](https://github.com/alphnology/palomar/pull/39))
- *(persistence)* retain status journals and add load diagnostics ([#38](https://github.com/alphnology/palomar/pull/38))
- *(testing)* add deterministic webhook test controls ([#37](https://github.com/alphnology/palomar/pull/37))
- *(testing)* add sandbox diagnostics and test-control clients ([#36](https://github.com/alphnology/palomar/pull/36))
- *(graph)* add booking templates and contract guards
- *(simulator)* improve chat, Flow interactions and media expiry ([#34](https://github.com/alphnology/palomar/pull/34))
- *(flows)* add metadata, previews and lifecycle webhooks ([#33](https://github.com/alphnology/palomar/pull/33))
- *(phone)* add QR images, contact book, storage and usernames ([#31](https://github.com/alphnology/palomar/pull/31))
- *(graph)* add bidirectional collection paging ([#30](https://github.com/alphnology/palomar/pull/30))

## [0.1.1](https://github.com/alphnology/palomar/compare/v0.1.0...v0.1.1) - 2026-12-16

### Added

- *(accounts)* update WABAs, add numbers and store compliance info ([#29](https://github.com/alphnology/palomar/pull/29))
- *(calling)* store audio codecs and voicemail settings ([#28](https://github.com/alphnology/palomar/pull/28))
- *(calling)* accept and read call_permission_mode ([#27](https://github.com/alphnology/palomar/pull/27))
- *(templates)* add catalog, product and carousel templates ([#26](https://github.com/alphnology/palomar/pull/26))
- *(templates)* add flow, call and contact buttons, offers and tap targets ([#25](https://github.com/alphnology/palomar/pull/25))
- *(templates)* add copy code authentication templates ([#24](https://github.com/alphnology/palomar/pull/24))
- *(templates)* archive, unpause, group and migrate templates ([#23](https://github.com/alphnology/palomar/pull/23))
- *(commerce)* send product and catalog messages and keep commerce settings ([#22](https://github.com/alphnology/palomar/pull/22))
- *(messages)* send voice call, address, contact request and carousel messages ([#21](https://github.com/alphnology/palomar/pull/21))
- *(profile)* set the business profile picture from an upload handle ([#19](https://github.com/alphnology/palomar/pull/19))
- *(webhooks)* say which subscription a held capture lacks ([#17](https://github.com/alphnology/palomar/pull/17))
- *(flows)* drive static Flow invitations through the form control API ([#20](https://github.com/alphnology/palomar/pull/20))
- *(graph)* inject HTTP faults into permission and app-alias reads ([#18](https://github.com/alphnology/palomar/pull/18))
- *(templates)* store and enforce message_send_ttl_seconds ([#16](https://github.com/alphnology/palomar/pull/16))

### Fixed

- *(simulator)* preview the first lines of a quoted reply ([#14](https://github.com/alphnology/palomar/pull/14))
- *(messages)* refuse Direct Send categories with Meta's errors ([#13](https://github.com/alphnology/palomar/pull/13))
- *(flows)* accept a multipart business encryption key upload ([#12](https://github.com/alphnology/palomar/pull/12))
- *(flows)* accept a JSON-encoded string action on Flow sends ([#11](https://github.com/alphnology/palomar/pull/11))

### Other

- tidy follow-ups from the voice, media url and permissions review ([#15](https://github.com/alphnology/palomar/pull/15))
- *(examples)* add a Paloma setup-as-code example and run it in CI ([#10](https://github.com/alphnology/palomar/pull/10))
- point repository links at the alphnology organization
- *(release)* skip the semver check in release-plz
- *(readme)* list calling under what it emulates

## [0.1.0](https://github.com/alphnology/palomar/releases/tag/v0.1.0) - 2026-12-12

### Added

- *(graph)* resolve the app alias to the token's app
- *(calling)* show calls in the simulator, activity feed and webhook console
- *(calling)* place business-initiated calls
- *(calling)* emulate user call permissions
- *(calling)* answer user-initiated calls through the Calling API
- *(webhooks)* deliver calls webhooks with connect and terminate samples
- *(calling)* emulate the Calling API settings edge
- *(ui)* report voice playback from the simulator
- *(graph)* add the me/permissions edge
- *(config)* accept further origins next to the public URL
- *(webhooks)* include the media url in inbound media webhooks
- *(messages)* report played for business voice messages
- *(messages)* support the voice flag on audio messages
- *(graph)* serve the phone and WABA health fields Chatwoot reads
- *(webhooks)* accept smb_message_echoes as an app webhook field
- *(graph)* add onboarding and integration test controls
- *(media)* send media by link, downloaded before sending
- *(automation)* reply to simulated users with conversational rules
- *(phone)* review display names and set search visibility
- *(ui)* add light, dark and system themes
- *(simulator)* open one user's chat from its own link
- *(ui)* refresh the look with one shared token set
- *(server)* scale to 1024 accounts, numbers and users
- *(server)* serve /health and open the portal from /
- *(ui)* list account messages and send files from the simulator
- *(graph)* serve health, messaging limit and marketing sends
- *(cli)* print a readable startup summary
- *(flows)* add endpoint-backed Flows with diagnostics
- *(flows)* add Flow management and static Flows
- *(interactive)* add CTA URL buttons and location requests
- *(templates)* add media and location headers and rich params
- *(uploads)* add Meta's resumable upload API for handles
- *(templates)* support named parameters and template buttons
- *(messaging)* add typing indicators and automatic reads
- *(webhook)* follow Meta's business-scoped user IDs
- *(compat)* verify Paloma and Pywa against Palomar
- *(ui)* expand API log rows and re-verify saved webhooks
- *(ui)* surface Graph errors and returned IDs in the portal
- *(webhook)* [**breaking**] add account and phone-quality test events
- *(ui)* add business portal and phone simulator
- *(server)* add WhatsApp Cloud API emulator server
- *(domain)* add HTTP-independent domain crate

### Fixed

- *(config)* match browser origins against each configured origin for the host
- *(messages)* widen the message ID run segment and fail startup without randomness
- *(media)* accept identity Content-Transfer-Encoding in multipart uploads
- *(messages)* keep message IDs unique across restarts
- *(phone)* report platform_type NOT_APPLICABLE before registration
- *(interactive)* accept a JSON-encoded string action
- *(params)* treat null object parameters as omitted
- *(ui)* show faults in the API log and tidy simulator details
- *(ui)* polish dialogs, results and Flow forms
- *(api)* follow Meta's QR, pricing and template error formats
- *(ui)* improve accessibility, confirmations and the curl example
- *(flows)* follow Meta's send, publish and endpoint rules
- *(templates)* guard header uploads and resume stalled ones
- *(ui)* style simulator forms and keep user drafts
- *(engine)* harden reactions, autosave retries and fault titles
- *(engine)* checkpoint state promptly and cap stored messages

### Other

- release with release-plz ([#7](https://github.com/alphnology/palomar/pull/7))
- build the ui job without debug info
- *(webhooks)* explain the app field subscription for WABA-only setups
- *(media)* correct the stale media support summary
- free the debug build before installing Playwright
- *(deps)* update crates flagged by cargo deny
- turn the README into a landing page and move the reference to docs/
- allow manual runs and keep LF checkouts on Windows ([#6](https://github.com/alphnology/palomar/pull/6))
- *(skills)* add an agent skill for using Palomar
- license Palomar under MIT
- add a Makefile for building, running and testing
- fix Windows clippy, runner disk space and the container build
- *(repo)* keep agent files and internal notes out of git
- *(compat)* cover M4b templates with Pywa
- *(ui)* upgrade Vite, Playwright and Vitest
- *(api)* [**breaking**] serve the control API under /_palomar
- *(ui)* share form primitives and choice controls
- add README with run, API and webhook guides
- add check, artifact, and container workflows
- *(release)* add preflight, distribution, and container scripts
- *(repo)* add toolchain pins and contributor guides
