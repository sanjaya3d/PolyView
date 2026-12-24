# Polyview: design and plan

## Goal
A fast, light Windows app to check 3D models without opening Blender.

## Design
- One window: toolbar on top, model in the middle, info panel on the right. "Show Logs" is the only popup.
- UI: follows the Polyview HTML design (orange #E87A24 on near-black).
- Formats: GLB/glTF, OBJ, STL, FBX. Not .blend.
- Rust, eframe/egui for the interface, wgpu for 3D drawing into an off-screen texture.

## Approaches considered
1. eframe + our own wgpu renderer (chosen): small, full control of view modes and screenshots, more code.
2. A ready-made 3D engine such as Bevy: quicker 3D features, much heavier app.
3. A web viewer wrapped in a desktop window: quickest, but not really a Rust viewer.

## Parts
1. Window, layout, orbit camera, grid, test cube (done)
2. GLB and OBJ loading; Open button, drag and drop, open by file path. Broken files must show a message, not crash. (done)
3. STL, FBX and textures, plus the new Polyview interface with view modes, lighting and export. (done)
4. Animation playback (GLB and FBX), Z-up toggle. (done)
5. Transparent screenshot, Show Logs, release build and file association steps. (done)
