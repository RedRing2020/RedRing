# Screen and Controls

## Screen Layout

| Part | Contents |
|---|---|
| Menu bar | "File" creates, opens, saves, and saves as a model file, loads a shape file, and exits (see "Model Files" below). "Machining" opens and closes the machining sequence, shows or hides the operation list, and opens the operation settings and sequence settings dialogs ([Cutting Simulation](./cutting_simulation_demo.md)). "View" → "Language" selects the language of the screen text. "Help" → "Controls" shows the list of keys, and "About" shows the version, the location of the log file, and a link to the manual |
| Model view | Shows the product shape, the stock, the toolpath lines, and the tool lines. It is drawn between the menu bar and the operation list or status bar (the view center and the center of rotation are the center of that area. Changing the height of the operation list does not change the zoom. When the view is fitted to the whole shape, for example after loading a shape, it is fitted into that area) |
| Progress bar at the top left | Appears when a cutting simulation is imported. Drag it with the left button to move to any time (scrubbing) |
| Status bar at the bottom of the screen | While a STEP file is being loaded, and while the shapes for display of an opened model file are built, shows the progress and a "Cancel" button. Shows the last message on one line: the results of loading a shape, calculating, and importing, and the reasons why an operation could not be done. Warnings are yellow and failures are red. Long messages are cut to one line. Press 📋 at the left to open a list of recent messages (newest first, in full; the text can be selected and copied) and, while a machining sequence is open, the state of the selected operation (calculation state, state of the CL in the space model, condition errors). While there are warnings or failures not yet seen in the list, 📋 is shown in yellow or red. While a machining sequence is open, the right side shows what can be done next for the selected operation (for example, that the result can be imported) |
| Window title | Shows the name of the open model file ("Untitled" until it is saved). When there are unsaved changes, `*` follows the name. When a cutting simulation is imported, shows the current time (`Snapshot 1/N`), the segment number, the remaining volume, and the playback speed |

## Model Files

The product shape and the machining sequence and operation (machining conditions and stock) are saved in one model file (extension `.rrm`) and can be opened again. One window handles one model file.

| "File" item | Key | Contents |
|---|---|---|
| New | `Ctrl+N` | Starts an empty space model (the machining conditions return to their initial values) |
| Open… | `Ctrl+O` | Opens the selected model file. It replaces the current space model |
| Save | `Ctrl+S` | Saves to the open model file. If it has not been saved yet, this works like Save As |
| Save As… | `Ctrl+Shift+S` | Saves to the selected file. Later saves go to that file |
| Load… | | Loads a shape file (STL or STEP) and adds it to the current space model |
| Exit | | Exits the app |

- When you drop a file onto the window, a model file is opened like "Open…", and an STL or STEP file is loaded like "Load…"
- A STEP file is added as one shape for each occurrence of a part in the assembly, at its placed position. When some elements (such as faces) cannot be read, or some parts are placed without their placement or are not loaded, the status bar shows the number of each as a warning, and the log has the reason for each element (kinds that did not occur are not shown). Parts placed with a scale or a mirror are not read yet
- A STEP file is read with the model tolerance of the space model (0.001 mm by default). When the tolerance written in the file is larger (the data is coarser than the model), the status bar shows the file value and the model value as a warning. The shape is still loaded, and the tolerances of its vertices and edges follow the file value (when the file value is too large for the size of the solid, they are limited to a bound set from the size of the solid; for a very small solid, the bound is the model tolerance). To work at the model tolerance, export a STEP file with a finer tolerance from the original CAD
- A STEP file is loaded in the background, and you can keep using the screen while it loads. The status bar shows the progress and a "Cancel" button. Cancelling adds nothing (while a large part is being read, it may take a few seconds to stop). Loading another shape file, New, and Open during the load are done after it finishes. Exit cancels the load and then exits
- When a model file is opened, the shapes for display are built in the background after the file is read. You can keep using the screen meanwhile, and the status bar shows the progress and a "Cancel" button. When they are built, the model file replaces the current space model. Cancelling keeps the current space model. Save, loading a shape file, New, and Open during this are done after the model file is opened. Exit cancels the opening and then exits
- When there are unsaved changes (a loaded shape, or changed machining conditions or stock), New, Open, and Exit (including the window's close button and the `Esc` key) ask whether to save them. "Yes" saves and continues, "No" discards the changes and continues, and "Cancel" does nothing (the buttons are named in the language of Windows). For Open, the question is asked after the file is chosen. If a STEP file is being loaded or a model file is being opened when you exit, the load or the opening is stopped before this question is asked. Answering "Cancel" to the question keeps the app open, but the load that was stopped is not restored
- After opening a model file again, you can import the results of the calculations done before (while the job manager keeps them)
- If the same model file is opened in two apps and saved in both, the one saved last is kept
- A model file saved by a newer version of the app may not open (the status bar shows why)

The screen text can be Japanese or English, selected with "View" → "Language" (Japanese at first). It changes at once, and the same language is used at the next start. The selected language is saved in a per-user settings file (`%APPDATA%\RedRing\settings.json` on Windows). The log text is English regardless of the screen language.

## Windows

| Window | How to open | Contents |
|---|---|---|
| Operation list (bottom of the screen) | "Machining" → "Open machining sequence". While it is open, `Shift+M` or "Machining" → "Operation list" shows or hides it | The table of the operations of the machining sequence, and calculating and importing the cutting simulation ([Cutting Simulation](./cutting_simulation_demo.md)) |
| Operation settings (dialog) | Double-click or right-click menu of an operation row, "Operation settings" in the operation list, or "Machining" → "Operation settings" | Input of the tool and machining conditions of the selected operation (put into the operation with "Apply") |
| Sequence settings (dialog) | "Sequence settings" in the operation list, or "Machining" → "Sequence settings" | Input of the stock (margins, precision) of the machining sequence (put into the sequence with "Apply") |
| Controls | `F1`, `h`, or "Help" → "Controls" | The list of key and mouse controls (the same as "Key Bindings" below) |
| Settings | `Shift+S` | Display settings. The tabs are "Display" (frame step distance, edge and face line display, how shading is turned off, cutting animation colors, gouge coloring), "Graphics" (overall level, face and edge display tolerances of product shapes, toolpath curve fineness), "Tool" (tool wireframe divisions), "File" (how the model tolerance is decided when loading STEP), and "Debug" (debug views) |

The "Graphics" tab of the settings panel sets how finely shapes are drawn. These settings are saved in the settings file with the language, and are not used in CAM calculations.

- "Overall level" chooses the face and edge display tolerances and the toolpath curve fineness together: "Performance" (faces 0.1 mm, edges 0.02 mm, toolpath curve chord tolerance 0.25 mm and max angle 30 degrees), "Standard" (faces 0.05 mm, edges 0.01 mm, 0.1 mm and 15 degrees; the default), and "Quality" (faces 0.01 mm, edges 0.005 mm, 0.03 mm and 7.5 degrees). The values of the chosen level appear in the fields below it. Changing a field one by one makes it "Custom"
- The fields set the face display tolerance (0.005 to 1 mm), the edge display tolerance (0.001 to 1 mm), and the toolpath curve fineness (chord tolerance, max angle, divisions)
  - Choosing a level or changing a field changes only the fields. "Apply" puts the face, edge, and toolpath values into effect together and saves them. "Revert", or closing the settings panel without applying, discards the changes in the fields
  - When an applied change of the face display tolerance is put into effect, the face triangles of the open model are rebuilt in the background with the new value. The status bar shows the progress and a cancel button, and the current triangles stay until the new ones are ready. If you cancel, the current triangles stay and the face, edge, and toolpath values applied together return to the values before applying. While shading is off, the current triangles are released and the new value is used the next time shading is shown
  - An applied edge display tolerance redraws the shape at once
  - While a cutting animation is shown, and while a model is being opened or loaded, the change is applied after that
  - For the sample data, the number of face triangles compared with 0.05 mm is 0.8 times at 0.1 mm, 2.5 times at 0.01 mm, and 4.3 times at 0.005 mm

While editing a field in the settings panel or a settings dialog, typed characters are not used as keys (except `Esc` to quit). While editing an operation name in the operation table of the operation list, `Esc` cancels the edit (it does not quit).

## Camera

| Control | Action |
|---|---|
| `Ctrl+left drag` | Rotate (it turns as if you grab the near side of a large ball placed at the center of the model view; near the left and right edges of a wide model view (the top and bottom edges of a tall one), it turns around the axis perpendicular to the screen) |
| `Ctrl+middle drag` | Pan (the visible shape follows the mouse, at any zoom) |
| `Ctrl+right drag` or `Ctrl+wheel` | Zoom |
| `r` | Reset the camera (fit to the shapes) |
| `t` | Standard CAD view |
| `f` | Front view |
| `e` | Emergency escape (bring back a camera inside a shape) |

## Key Bindings

The same as the "Controls" window opened with the `F1` or `h` key.

| Category | Key | Action |
|---|---|---|
| Camera | `r` | Reset the camera |
| | `t` | Standard CAD view |
| | `f` | Front view |
| | `e` | Emergency escape (bring back a camera inside a shape) |
| Cutting simulation | `Shift+M` | While a machining sequence is open, show or hide the operation list (calculate with "Calculate") |
| | `F2` | While the operation list is shown, rename the selected operation |
| | `Shift+L` | While a machining sequence is open, import the latest cutting simulation calculated with the current conditions |
| | `k` / `j` | Step forward / back by the frame step distance |
| | `.` / `,` | Move the tool to the next / previous segment endpoint |
| | `Space` | Play / pause |
| | `Shift+J` | Stop playback and go to the start |
| | `+` / `-` | Double / halve the playback speed |
| Display | `w` | Solid / wireframe |
| | `v` | Show or hide the toolpath lines |
| | `Shift+V` | Show or hide the tool lines |
| Application | `Ctrl+N` | New space model |
| | `Ctrl+O` | Open a model file |
| | `Ctrl+S` | Save |
| | `Ctrl+Shift+S` | Save as |
| | Drop a file | Open a model file, or load an STL shape |
| | `Shift+S` | Show or hide the settings panel |
| | `F1` / `h` | Show or hide the Controls window |
| | `Esc` | Quit |

- `w`: switches between the solid view and the wireframe view (triangle edges)
- `v`: the toolpath lines are all visible through the stock surface, so hide them to see how the stock is cut
- The shown or hidden state is kept after stepping, playback, importing, and "Apply Settings"

## Debug Views

The debug views of a line segment, circle, arc, triangle, and the inverse offset shape are shown with the buttons on the Debug tab of the settings panel (`Shift+S`), not with keys. "Back to the normal view" on the Debug tab returns to the product shape and cutting animation shown before the debug view (the same frame and the same camera direction). While a debug view is shown, stepping and playback of the cutting animation are not available. The inverse offset shape view is drawn without changing the camera direction or zoom (a camera moved in that view is kept after going back to the normal view), and the toolpath lines of the imported cutting simulation are drawn over it (so you can check that the tool tip follows the top of the inverse offset shape). Show or hide the lines with the `v` key, as in the normal view. If the tool of the imported result differs from the tool of the current conditions (type or radius), the lines do not match the inverse offset shape, and the status bar tells you so.

"Show" under "Inverse Offset Shape" on the Debug tab builds the same inverse offset shape as toolpath generation from the target faces and the tool of the conditions, and shows its elements in colors by role (the product shape is not shown; nothing is shown if the conditions have an error).

| Color | Element |
|---|---|
| Yellow | Faces whose height is used (faces facing up) |
| Blue | Faces whose height is not used (vertical faces and undercut faces, offset outward) |
| Purple | Faces facing down in an open shape, offset upward |
| Red | Faces of a shape whose outside (the side without material) could not be determined |
| Green | Vertices (ball: sphere; flat: a disk only at vertices the tool bottom rests on) |
| Light blue | Edges (ball: cylinder; flat: the part touching the edge of the shape swept by the disk rim along the edge) |

Spheres, cylinders, and disks are split into triangles in 10° steps for display (used only for display, not for calculation).
