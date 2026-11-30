# Changelog

All notable changes to TurboCommander Lite are listed here.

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
