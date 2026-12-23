# Streaming services and DJCraft

Status: 2026-12-24. Survey by web search; sources are listed at the end with their kind.
Statements marked (secondary) rest on DJ press, forum posts or other projects' issue
trackers and were not confirmed against the service's own contract text.

## Short version

- No commercial streaming service can be used in DJCraft. Each one lets DJ software play
  its catalog only under a written partner agreement. DJCraft has none.
- What works today is music you hold yourself: folders, libraries of other DJ software, and
  a Plex Media Server (by file path, or fetched from the server into a cache).
- OpenSubsonic servers (Navidrome and others) and Jellyfin are planned. Their interfaces are
  open and the music is the user's own, so nothing but work stands in the way.
- The application shows the same picture in `File -> Music Sources...`; the command line
  prints it with `djcraft-cli music-sources`.

## Where the commercial services stand

| Service | DJ use by an application without a contract | Basis |
| :--- | :--- | :--- |
| Spotify | Not allowed. The developer policy lists DJ and mix applications (segue, mix, overlap of Spotify content) as a disallowed use. DJ playback exists only inside partner applications, without offline cache. | Spotify developer compliance page, Spotify support page (primary) |
| TIDAL | Previews only, and only through TIDAL's own player module. Full tracks need a partnership. Developer terms are reported as non-commercial. | TIDAL SDK overview (primary); issue trackers (secondary) |
| SoundCloud | Registering an application needs an Artist Pro subscription and a client secret that must stay private. Playing the catalog in DJ software is a partner arrangement. | SoundCloud registration page (primary); blogs (secondary) |
| Beatport / Beatsource | Partner access only; no self-service sign-up was found. The two services merged in 2026. | (secondary) |
| Apple Music | Found only inside partner applications (since 2025). The developer terms were not checked. | (secondary) |

The applications that do have these services (Serato, rekordbox, djay, Engine DJ, VirtualDJ,
Traktor) are commercial products with signed agreements. Mixxx, the established open-source
DJ application, has no streaming service at all.

## Why this is hard for an open-source application

This section is our reading of the situation, put together from the sources below and from
how the partner applications behave. No contract text was available.

1. **A secret key.** The service gives the application a client secret. Source code that is
   public cannot hold one, and a key shipped in a public binary can be read out.
2. **Restrictions the application must enforce.** Partner applications visibly restrict
   streamed tracks: no recording of the mix, no permanent offline copy, and for some
   services no stem separation. In an open-source application any user can remove such a
   check, so the application cannot promise it.
3. **Protected audio.** Streams are delivered encrypted for the partner's player. Decoding
   them in our own engine needs keys and often a licensed decryption component.
4. **Label terms behind the service.** The service passes on what its licensors demand, so
   it cannot simply waive points 1 to 3 for a small project (secondary: Mixxx community).
5. **Public performance.** Consumer subscriptions are for personal use. Playing them at a
   public event is outside those terms whatever the software does (Spotify support page).

## What a partner agreement is likely to ask of DJCraft

Expect these in a first conversation with any of the services. Treat the list as questions
to clarify, not as known contract terms.

- A legal entity as contract partner, and a named technical contact.
- Release builds signed by that entity, with the service's credentials added at build time
  from outside the repository. Community builds from source would not have the service.
- Sign-in by the user's own subscription (OAuth), tokens kept in the operating system's
  credential store.
- No recording, broadcast or export of streamed audio; streamed tracks excluded from stems
  and from any file export.
- Offline storage either forbidden or limited to an encrypted locker with an expiry.
- Reporting of plays to the service.
- The service's branding rules, and review of the integration before release.
- Possibly a minimum user base, a fee, or revenue share.

## If an agreement exists one day

Nothing is built for this yet; `File -> Music Sources...` says so for each service. The
work would be:

1. A `StreamingSource` interface in `djcraft-core`: sign in, search, browse playlists, fetch
   a track for a deck. The Plex reader (`library_import/plex.rs`) is the model: server
   tracks get a prefixed library path (`plex:...`) and are resolved to audio when a deck
   or the analyser asks for them (`local_audio_path`).
2. One adapter per service behind a Cargo feature that is off in the public build, compiled
   in only for signed releases, with credentials read from the build environment.
3. A per-track flag "streamed" that switches off recording, stems, export and the permanent
   cache for that track, enforced in the engine and visible in the deck.
4. A row in `music_sources.rs` moving from "Needs a partner agreement" to "Works", and the
   sign-in controls in the Music Sources window.

A user who holds an agreement of their own (for example a venue or a company building on
DJCraft) would need the same four steps; their credentials go into their own build, never
into this repository.

## What works without any agreement

| Source | State | How |
| :--- | :--- | :--- |
| Music folders | Works | `Setup -> Music` |
| Libraries of other DJ software | Works | `Setup -> Music`, `djcraft-cli library-import` |
| Plex Media Server, files reachable | Works | `Setup -> Music -> Plex`, `djcraft-cli plex-import` |
| Plex Media Server, files not reachable | Works | Tick "Play from the server", or `plex-import --from-server`. Each track is fetched into a cache (default limit 10 GB, oldest files go first) when it is loaded or analysed. The first load needs the server; later loads play from the cache. |
| OpenSubsonic servers, Jellyfin | Planned | - |
| Jamendo (Creative Commons catalog) | Not planned | API free for non-commercial use only; licence differs per track. |

Server tracks are whole files in the cache, decoded like any local file, so stems, recording
and analysis work on them. That is acceptable because it is the user's own music on the
user's own server.

## Sources

Primary (the service's own pages):

- Spotify developer compliance tips: https://developer.spotify.com/compliance-tips
- Spotify, using Spotify with DJ software: https://support.spotify.com/us/article/dj-integration/
- TIDAL SDK overview: https://developer.tidal.com/documentation/api-sdk/api-sdk-overview
- SoundCloud, register an app: https://developers.soundcloud.com/docs/api/register-app
- Jamendo API terms of use: https://devportal.jamendo.com/api_terms_of_use

Secondary:

- Mixxx issue 14918, Beatport integration: https://github.com/mixxxdj/mixxx/issues/14918
- Mixxx forum, TIDAL streaming: https://mixxx.discourse.group/t/mixxx-support-for-tidal-streaming/21555/2
- Digital DJ Tips, streaming services for DJs 2026: https://www.digitaldjtips.com/best-music-streaming-services/
- DJ.Studio, DJ software for streaming 2026: https://dj.studio/blog/dj-software-streaming-comparative-benchmark
- Beatport API documentation: https://oauth-api.beatport.com/
- recvrd issue 311, TIDAL provider: https://github.com/recvrd/recvrd/issues/311
