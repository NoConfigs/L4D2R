<p align="center">
  <img src="launcher/assets/logo.png" alt="L4D2R logo" width="560">
</p>

<p align="center">
  <b>Left 4 Dead 2, rebuilt from scratch in Rust, for PC and iPhone.</b><br>
  <sub>Early testing · approximately 74% toward retail parity (estimate 24 December 2026)</sub>
</p>

---

## About the project

L4D2R is a ground-up rewrite of Left 4 Dead 2's game engine. It's written in Rust on the [Bevy](https://bevyengine.org/) engine, not built on Valve's Source engine. It reads the original maps, models, textures, sounds and scripts straight from **your own copy of Left 4 Dead 2**, and plays them on new code. Nothing from Valve is bundled with it.

The goal is a 1:1 match with the original: the same AI Director, the same special infected behaviour, the same weapons, music and sound mixing. Each system is checked against the real game by:
- comparing numbers with the game's own settings and code;
- comparing side-by-side screenshots and recordings at the same spot.

Because the engine is new, the game also runs where Left 4 Dead 2 never did. There is an **iPhone version** with touch controls, and an iPhone and a PC can play together over the same Wi-Fi.

> L4D2R is a fan project. It is not made, endorsed or supported by Valve. You need to own Left 4 Dead 2 on Steam to play.

> [!WARNING]
> **Everything is a work in progress.** Expect bugs, missing features and crashes. As the project moves closer to a full 1:1 match, things will keep changing: weapons, AI, lighting, sound and menus may look, sound or feel slightly different from one build to the next, and from the original game.

## Progress

**Last updated: 24 December 2026.** Source baseline: [`c5e3000`](../../commit/c5e3000e746633cc803d194faf8f22a759e31afa).

These are rough engineering estimates of retail parity, not measured completion percentages or a count of passing tests. The overall estimate has been revised from approximately 72% to 74%, using the prior estimate as a baseline and the average of the modest per-area revisions below. Areas without newly demonstrated progress retain their previous estimates. Broad retail and cross-platform validation still remains.

| Area | Updated estimate | | Latest status |
| --- | --- | --- | --- |
| Director (pacing, hordes, specials, bosses, finales) | 85% | `████████░░` | Existing pacing and finale support; broader retail scenarios remain unverified. |
| Audio (sound, reverb, music, dialogue) | 82% | `████████░░` | Existing playback and mixing; cue timing needs further retail comparisons. |
| Engine core (maps, assets, collision, map logic) | 83% | `████████░░` | Runtime entity initialization, animated attachments, collision independent of visibility, template spawning and map restart cleanup improved. |
| Survivors (movement, weapons, items, bots) | 81% | `████████░░` | Player/bot firearm penetration, explosive rounds, melee/shoves, chainsaw contacts and water-level checks improved. |
| Menus and HUD | 71% | `███████░░░` | Audio-slider touch/mouse interaction fixes on main; iPhone retest needed. |
| Rendering (lighting, particles, gore, glows) | 63% | `██████░░░░` | Model pose and attachment updates; broader visual parity remains open. |
| Game modes (campaign, survival, versus, scavenge) | 70% | `███████░░░` | Prop damage and force restrictions respect inactive Survival rounds; broader mode parity remains open. |
| Infected (commons, specials, Tank, Witch) | 59% | `█████░░░░░` | Posture-specific collision hulls, explosive hit handling and local Charger victim timing improved. |
| Physics (props, ragdolls) | 55% | `█████░░░░░` | Runtime physics initialization, mass/force rules, motion thresholds, damage profiles and collision tracing improved; full IVP integration still pending. |
| Multiplayer | 50% | `█████░░░░░` | Existing PC/iPhone LAN support and Xbox System Link development; end-to-end Xbox interoperability still unverified. |
| **Overall (estimated)** | **≈74%** | `███████░░░` | **Up approximately 2 percentage points; full parity remains unverified.** |

### Latest development milestone

- **25 December:** Completed survivor hit ordering and friendly-fire/contact handling for firearms, chainsaw, mounted guns and pinned survivors; 267 selected Codex tests passed. Corrected head light-warp sampling to respect the material's Lambert mode, used the studio model lighting origin for survivors, and blended map ambient probes using distance weights and authored alternate leaves. The combined Windows candidate passed 46 focused combat regressions and 3 lighting/animation regressions, loaded all 2,251 Hotel props with zero diagnostics, and rendered the survivor lineup and bathroom with flashlight off/on. Some bathroom props have black baked lighting authored in the map; these remain dark without a light, and the flashlight reveals their surfaces. Exact side-by-side retail and phone/Xbox comparisons remain outstanding.
- **23 December:** 56 focused tests passed for runtime entities, animation/bone attachment and collision changes. Windows build validated the Hotel map with all 2,251 prop instances and no diagnostics.
- **24 December:** 240 selected gameplay tests passed with zero failures. Changes include model-derived prop health and damage/force filters, improved prop movement initialization and contact tracing, weapon-specific hit forces, bullet penetration, explosive damage absorption and shielding, and water checks.
- **Charger animation:** a shared pound-cycle clock keeps the locally controlled Charger's pinned victim in phase across loop boundaries. Regression test passed; live pin/release/repin retest remains outstanding.
- **Build status:** the latest source is on main. [iOS workflow #112](../../actions/runs/51627323333) was cancelled before compilation; no IPA was produced. Windows and iOS builds are validated separately; a packaged build is not proof of hardware gameplay parity.
- **Next:** complete and validate the friendly-fire follow-up, profile gameplay and prop trajectories, and continue retail comparisons for animations, AI, physics, rendering and multiplayer.

### Done

- All 14 campaigns load and play through, including every finale and its rescue.
- The AI Director: pacing, intensity, hordes, panic events, special-infected timers and Tank/Witch placement, ported from the original game's code.
- Survivor bots that fight, heal, revive, pick up items and follow you.
- All six special infected, the Tank (rock throws, punches) and the Witch (sitting, wandering and the bride).
- Common infected with uncommon types, door breaking, dismemberment and blood.
- Weapons, melee, throwables (pipe bomb, molotov, bile jar), medkits, pills, adrenaline and defibrillators.
- Incapacitation, ledge hangs and black-and-white.
- Sound: original sound scripts, distance falloff, occlusion and automatic room reverb.
- Music: Tank, Witch, horde drums, grabs, downed, death, safe room and finale music.
- Character dialogue from the original response rules.
- Survival mode with timer and medals.
- Realism, and Versus and Survival Versus against bots: you play a half as the survivors, then a half as the infected.
- Scavenge halves as the survivors: generator, gas cans, clock and overtime.
- Rescue closets: a survivor bot dead for a minute comes back in a nearby closet, waiting for a teammate to open the door.
- Weapon spread, recoil and bullet penetration from the weapon scripts, the Witch's headshot stumble, and map colour correction.
- Laser sights drawn with the original particle effects: the first-person beam and dot, plus the beam on survivor bots' guns.
- No new special infected while a Tank is alive (unless you run past it), and quiet set-up time in finale areas, as in the original game.
- Gauntlet finales (The Parish, Cold Stream): bots aren't slowed by common infected hits, and a Tank's car throws survivors rather than downing them.
- Survivor bots choose guns like the original bots, drop the gun they replace, and pick up laser sights and upgrade ammo.
- Mounted guns (the .50 cal and the minigun): they turn with your aim, fire from the muzzle, overheat, hurt teammates by friendly fire and shoot down Tank rocks.
- Screen shake from Tank rocks, Boomer explosions, Charger impacts, mounted guns, barrels and the map's own shake events.
- Explosive fuel barrels: shooting or burning them sets them alight and blows them up, and the blast staggers nearby special infected, slows the Witch and starts a fire. Bots' bullets can set them off too.
- Main menu, options, lobby, chat, scoreboard and HUD.
- Local and LAN multiplayer, including iPhone ↔ PC.
- iPhone: touch controls, an adjustable HUD, and in-app Steam sign-in to download your game files.

### Still to do

- Versus and Scavenge between players: teams and infected players over the network, and the Scavenge team swap and scoreboard.
- Smarter special-infected AI (they use the original numbers but simpler decisions).
- Original physics engine behaviour for props and ragdolls (currently a close reconstruction).
- The flashlight's projected texture and full model lighting.
- Lag compensation and client prediction for online play.
- Rescue closets for human players (bots are rescued; a dead player still restarts the chapter offline), save and resume, and fuller mutation support.
- Phone memory use on the largest maps.

## Install

### Windows PC

1. Install Left 4 Dead 2 through Steam.
2. Install the [Rust toolchain](https://rustup.rs/) and the Visual Studio C++ Build Tools (with a Windows SDK).
3. Download this repository (**Code → Download ZIP**, or `git clone`).
4. Build the launcher once:
   ```powershell
   powershell -ExecutionPolicy Bypass -File tools/build-launcher.ps1
   ```
5. Open **L4D2R Launcher.exe** and pick your Left 4 Dead 2 folder. Choose your video settings and press **Build & Play**. The first build takes several minutes; after that, **Play** starts the game straight away.

Your installed game is never modified. More detail is in [launcher/README.md](launcher/README.md).

### iPhone

1. Download `L4D2Rewrite.ipa` from the latest successful **Build iOS IPA** run on the [Actions](../../actions/workflows/ios.yml) page (under *Artifacts*).
2. Install it with [Sideloadly](https://sideloadly.io/) or [AltStore](https://altstore.io/) using your Apple ID.
3. Open the app, tap **Sign in with Steam** and download the starter pack. Your account must own Left 4 Dead 2. You can also copy a PC install's game folders into *Files → On My iPhone → L4D2 Rewrite → Left 4 Dead 2*.
4. Close and reopen the app once the download finishes.

Tip: a **render scale** of 2 (in the touch settings) runs much faster and uses far less memory than 3.

## Reporting bugs

Open an [issue](../../issues) with what you did, what you expected and what happened. Screenshots help a lot.

On iPhone, please attach `l4d2r-log-previous.txt` from *Files → On My iPhone → L4D2 Rewrite*. It's the log of your last session, including any crash. On PC, attach `runtime/launcher-build.log` for build problems.

## For developers

- [ios/README.md](ios/README.md) and [mobile/steam-installer/README.md](mobile/steam-installer/README.md): iPhone build and Steam downloads.

Run the tests with `cargo test --offline --release --bin l4d2-rewrite`.

## License

L4D2R's source code is licensed under the [Apache License 2.0](LICENSE). See also [NOTICE](NOTICE).

Third-party components keep their own licences: see [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt) and [docs/L4D2R_INTEGRATION.md](docs/L4D2R_INTEGRATION.md). Left 4 Dead 2 and its game content belong to Valve and are not covered by this licence.
