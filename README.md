# Polyview

## Install
Run Polyview-Setup.exe. You can choose the install folder, and whether to add
Polyview to the "Open with" menu and a desktop shortcut.
To open a type with a double click: right click a file, Open with, Choose another
app, Polyview, Always.
Uninstall from Windows Settings, Apps.

File Explorer thumbnails: keep "Thumbnails in File Explorer" ticked, then view a
folder with large icons. If old blank icons stay, clear the thumbnail cache with
Disk Cleanup and restart the PC. Files over 200 MB get no thumbnail.

## Build it yourself
1. Install Rust from https://rustup.rs (with the C++ build tools).
2. Install NSIS from https://nsis.sourceforge.io (only needed for the installer).
3. Double click build.bat. You get dist\Polyview.exe and dist\Polyview-Setup.exe.

## Using it
The globe button in the toolbar opens the website (change WEBSITE in src/app.rs).

Wire Color, under Overlays, sets the wireframe line colour.

Open a model with the Open button, Ctrl + O, drag and drop, or:
  dist\Polyview.exe "C:\path\to\model.fbx"
Formats: GLB, glTF, OBJ, STL, FBX.

Export (GLB, OBJ, STL) saves shape, and colours in GLB only. Textures are not exported.
STL files are treated as Z-up.

The camera button saves a transparent PNG at twice the viewport size.
The list button next to it shows the logs.

Controls: left or middle drag to rotate, right drag or Shift + middle to pan,
mouse wheel to zoom, F or double click to fit, Space to play or pause.

Animation: GLB/glTF (object, bone and shape key) and FBX (object and bone).
FBX shape keys and geometry caches are not played.
Export saves the pose shown on screen, without the animation.

Fonts in assets/ keep their own licences (see the LICENSE files there).
