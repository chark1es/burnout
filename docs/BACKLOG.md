# Backlog

## Realistic 3D figure

The stick figure is drawn in perspective from the saved 2D poses. See [Figure](REDESIGN.md#figure). This entry is about the human mesh.

Shelved on 29 December 2026 at the owner's request. The unfinished work is on the branch `backlog/3d-figure`.

- **There:** a clothed human mesh in two builds from MakeHuman's CC0 assets (433 KB) with the script that makes it, a 3D skeleton with joint limits, posing by dragging a hand or foot, a WebGL2 renderer, equipment, and conversion of saved 2D poses.
- **Missing:** the redesigned pose editor, a final check of the 12 starter moves in 3D, and testing on phones.
- **To resume:** merge the branch, raise the data schema version (the pose format changes), and convert saved movements with `anim::migrate_v1`.
