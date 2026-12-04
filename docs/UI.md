# UI fidelity notes

Compared against the installed PowerToys UI with `tests/visual/` (`shot.py ref|ours`, `compare.py`): same fixture state, dark and light,
collapsed / expanded / empty / both dialogs. Content-area pixel difference (> 24 levels): empty state 0.3%, expanded dark 1.1%, expanded light 1.5%
(remaining differences: title-bar icon is our own branding, the expanded header's darker bottom hairline in light mode, sub-pixel text positions).
The two dialogs are geometrically identical. "Pixel-perfect" is **not** claimed.

Workarounds for what windows-reactor 0.101 lacks:
* `SettingsExpander`/`SettingsCard` (CommunityToolkit) -> `Expander` + `Border` rows; measured colors are applied through `ResourceOverrides`
  per color scheme (overrides only accept fixed colors, so they are re-issued on scheme change). The stock template pads content by 16, countered by a -16 margin.
* Chrome-less text button / chevron chrome -> `ResourceOverrides` on button/expander keys.
* `ContentDialog` is attached to two different nodes (only one dialog per node works); never open at first render.
* Window icon needs a file: the embedded ICO is written once to `%TEMP%\FileLocksmithRS`.
* Window height is not specified by the original (system default); 600 px client height is used, width matches (680 outer).
* The window opens centered in the work area of the monitor the mouse is on (`initial_position`, computed from the monitor's DPI and the 8 px invisible resize border; the title bar is part of the 600 DIP client height). Verified centered to the pixel at 100% DPI on one monitor only; other DPI scales and multi-monitor placement are computed but untested.
* A footer row (version, author "Mew", and a GitHub button that opens the project page in the browser) is an addition; the original has none. It takes about 28 px of the list area.
* The shell/ListView of the original is replaced by `ItemsRepeater` in a `ScrollViewer`.

Not verified: other DPI scales (only 100% available), keyboard toggle of expanders (Space/Enter), Esc closing dialogs, screen readers.
