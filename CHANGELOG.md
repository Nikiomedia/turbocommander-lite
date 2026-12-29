# Changelog

All notable changes to TurboCommander Lite are listed here.

## 0.3.6 – 2026-12-29

### Fixed
- **An archive with a file of its own name**: If an archive contained a file with the archive's own name, for example a
  *Photos.zip* inside *Photos.zip*, extracting it next to the archive and choosing *Overwrite* destroyed the archive.
  Now the archive always stays, and the extracted file becomes *Photos (2).zip*.
- **Overwriting from archives**: The existing file was emptied before the new one had been read. If the archive was
  damaged or the job was cancelled, the good old file was gone. Now it is only replaced when the new one is complete. For
  files of 8 MB and more, this needs space for both for a moment, and another program must not have the old file open.
- **Names with a colon in ZIP archives**: An entry with a full path such as `C:/Data/a.txt` was written to that place
  instead of the chosen folder. Now everything stays inside the chosen folder, and colons in names become underscores.

## 0.3.5 – 2026-12-29

### Fixed
- **Moving links to folders**: Moving such a link (a junction or a symbolic link) to another drive also took all files
  out of the folder it points to. Now only the link disappears, and the folder keeps its files. Links inside a folder
  that is moved to another drive stay in their old place and are reported. Before, an empty folder took their place.
- **Moving within the same folder**: If both panes showed the same folder in different spellings, for example `D:\Data`
  and a typed `d:\data`, moving something there deleted the empty folders in the selection without a message. The same
  happened when one pane reached the folder through a link or a network share. Now such a move changes nothing and
  says so, and copying creates duplicates such as *Name (2)*, as it does when both panes show the same spelling. Empty
  folders also no longer disappear when a folder moves up into one of the same name.
- Undoing a move to another drive also brings back empty folders. Before, they disappeared in both places.

## 0.3.4 – 2026-12-22

### Fixed
- Renaming by clicking the name of a selected file again now starts by itself after the short pause. Before, the
  input field only appeared once the mouse was moved.

## 0.3.3 – 2026-12-02

### New
- **Info under the mouse**: When the mouse rests on a file or folder for a moment, a small panel below the pointer
  shows what there is to know about it. It lists the full name (handy in the thumbnail view, where long names are
  cut off), the type, the size with the exact number of bytes, the modified and created dates, the address of an
  internet shortcut (`.url`), the target of a shortcut (`.lnk`), the folder of a search result or the original
  folder of an item in the Recycle Bin, and attributes such as read-only, hidden or online only. The panel goes
  away as soon as the mouse moves on. After typing, clicking or scrolling it only comes back once the mouse has
  moved, so it never covers the list while you work with the keyboard. It can be switched off in the menu (*Hide
  info under the mouse*).

## 0.3.2 – 2026-11-30

### New
- **Commands of the file type**: The context menu of a file now lists the commands its file type registers in
  Windows, just like Explorer. For example *Run with PowerShell* and *Edit* for `.ps1` scripts, *Run as
  administrator* for programs and batch files, *Print* or *Set as desktop background* for pictures. They appear
  between *Open* and *Open with …*; names come from Windows in its display language.

### Fixed
- **Open with …** did nothing for files that already had an associated program. It now shows the Windows dialog
  for choosing an app, including the option to always use it for this file type.

### Changed
- **F8 creates a new file**: The F8 button in the bar at the bottom and the F8 key now create a new, empty file in
  the current folder (asking for its name, as F7 does for folders). Until now this was only available through
  Shift+F4, which still works, and the context menu. Deleting stays on Del (Shift+Del: permanently) and in the
  context menu; F8 no longer deletes.

## 0.3.1 – 2026-11-30

### Fixed
- **Double-click** sometimes started renaming or did nothing at all instead of opening the item. It happened
  whenever there had been another click within about a second before: selecting the item first, opening the
  previous folder, pressing a button. The user interface library then counted the double-click as a triple-click
  and reported no double-click, so the program saw a single click, which on the name of the selected item starts
  renaming. TurboCommander Lite now recognises double-clicks itself, the way Windows does: only the time and
  distance to the previous click count (using the double-click speed set in Windows), and after a double-click
  counting starts over. This applies to the file list, the thumbnail view and the other places that react to a
  double-click (fitting a column to its content, resetting the dividers and the thumbnail size).

## 0.3.0 – 2026-11-26

First edition of **TurboCommander Lite**, the free edition of TurboCommander, based on TurboCommander 0.3.0.

### Included
Two panes with tabs, quick view for pictures, text and Windows previews, thumbnail view, columns of your choice,
search as you type and in subfolders, folder sizes, drag & drop (also from the browser), network, OneDrive, Dropbox
and phones next to the drives, cloud status, Recycle Bin, phones and cameras on a cable, Explorer's Quick access as
favorites, ZIP archives, undo for copy, move, delete and rename, background copying with progress, light and dark
theme, English and German, settings backup.

### Only in the full version
Batch rename, FTP/FTPS/SFTP, comparing and syncing folders, video and music playback in the quick view, Media Info
and media columns, search inside files and by size and date, *What is locking this file?*, custom tools,
workspaces, the gallery, 7z/RAR/TAR archives and the transfer list. Their keyboard shortcuts show a short note, and
*Menu → What the full version adds …* lists them and leads to the full version on Patreon.

### Different from the full version
- Settings live in `%APPDATA%\TurboCommander Lite`, so both editions can be used on the same PC without touching
  each other's settings. A settings backup made with the Lite edition can be restored in the full version.
- The program file is `TurboCommanderLite.exe`.
