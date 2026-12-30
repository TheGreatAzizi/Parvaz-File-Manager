// SPDX-License-Identifier: GPL-3.0-or-later
//! Tiny bilingual (English / Persian) text catalogue.
//!
//! The language is chosen once at startup from `PARVAZ_LANG` (en/fa) or the
//! system locale (`LANG` / `LC_ALL`). File manager UI strings go through
//! [`tr`] so the whole app can be flipped to Persian with proper RTL layout.

use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Fa,
}

static LANG: OnceLock<Lang> = OnceLock::new();

pub fn init() -> Lang {
    let env_override = std::env::var("PARVAZ_LANG").ok().filter(|s| !s.is_empty());
    let lang = match env_override {
        Some(v) => {
            let v = v.to_lowercase();
            if v.starts_with("fa") { Lang::Fa } else { Lang::En }
        }
        None => match crate::config::Config::stored_language().as_deref() {
            Some("fa") => Lang::Fa,
            Some("en") => Lang::En,
            _ => system_locale_lang(),
        },
    };
    let _ = LANG.set(lang);
    lang
}

fn system_locale_lang() -> Lang {
    let val = std::env::var("LC_ALL")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("LC_MESSAGES").ok().filter(|s| !s.is_empty()))
        .or_else(|| std::env::var("LANG").ok());
    match val {
        Some(v) if v.to_lowercase().starts_with("fa") => Lang::Fa,
        _ => Lang::En,
    }
}

pub fn lang() -> Lang {
    *LANG.get().unwrap_or(&Lang::En)
}

pub fn is_rtl() -> bool {
    lang() == Lang::Fa
}

/// Look up a UI string. Unknown keys fall back to English and then to the key.
pub fn tr(key: &'static str) -> &'static str {
    match lang() {
        Lang::En => en(key),
        Lang::Fa => {
            let fa = fa(key);
            if fa.is_empty() { en(key) } else { fa }
        }
    }
}

fn en(key: &str) -> &'static str {
    match key {
        // sidebar / places
        "places" => "Places",
        "devices" => "Devices",
        "home" => "Home",
        "desktop" => "Desktop",
        "documents" => "Documents",
        "downloads" => "Downloads",
        "pictures" => "Pictures",
        "music" => "Music",
        "videos" => "Videos",
        "trash" => "Trash",
        "computer" => "This PC",
        // This PC overview
        "folders" => "Folders",
        "drives" => "Drives & partitions",
        "removable_devices" => "Removable drives",
        "optical_drives" => "Optical drives",
        "phones_cameras" => "Phones & cameras",
        "network_locations" => "Network locations",
        "other_devices" => "Other devices",
        "no_devices" => "No drives or devices found",
        "no_devices_body" => "Connect a USB drive or phone, or mount a network share to see it here.",
        "pc_subtitle" => "Drives, partitions, phones and network locations",
        "not_mounted_short" => "Not mounted",
        // actions / menus
        "open" => "Open",
        "open_with" => "Open With…",
        "open_with_title" => "Open With",
        "open_with_choose" => "Choose an application to open this file:",
        "always_use_app" => "Always use this application for this type of file",
        "default_app" => "Default",
        "open_with_no_apps" => "No application is registered to open this type of file.",
        "open_with_failed" => "Could not open with the selected application",
        "open_with_default_failed" => "Could not set the default application",
        "open_new_tab" => "Open in New Tab",
        "open_terminal" => "Open Terminal Here",
        "copy" => "Copy",
        "cut" => "Cut",
        "paste" => "Paste",
        "copy_path" => "Copy Path",
        "duplicate" => "Duplicate",
        "rename" => "Rename…",
        "batch_rename" => "Batch Rename…",
        "batch_rename_title" => "Batch Rename",
        "batch_rename_action" => "Rename All",
        "batch_rename_duplicate" => "Two items would end up with the same name.",
        "copy_to" => "Copy to…",
        "move_to" => "Move to…",
        "copy_here" => "Copy here",
        "move_here" => "Move here",
        "move_to_trash" => "Move to Trash",
        "delete_permanently" => "Delete Permanently…",
        "restore" => "Restore",
        "empty_trash" => "Empty Trash…",
        "new_folder" => "New Folder…",
        "new_file" => "New File…",
        "new_tab" => "New Tab",
        "close_tab" => "Close Tab",
        "reopen_tab" => "Reopen Closed Tab",
        "toggle_hidden" => "Show Hidden Files",
        "hide_hidden" => "Hide Hidden Files",
        "toggle_preview" => "Toggle Preview Pane",
        "toggle_split" => "Split View (Two Panels)",
        "view_list" => "List View",
        "view_grid" => "Icon View",
        "view_columns" => "Column View",
        "view_toggle" => "View Mode",
        "show_hidden" => "Show Hidden Files",
        "main_menu" => "Main Menu",
        "pref_view_defaults" => "View Defaults",
        "sc_embedded_terminal_sc" => "Embedded terminal",
        "sc_indexed_search_sc" => "Indexed search",
        "sc_tags_sc" => "Tags & rating",
        "sc_select_invert_sc" => "Invert selection",
        "sc_select_pattern_sc" => "Select by pattern",
        "sort_by" => "Sort By",
        "sort_name" => "Name",
        "sort_size" => "Size",
        "sort_type" => "Type",
        "sort_modified" => "Modified",
        "sort_reverse" => "Reverse Sort Order",
        "refresh" => "Refresh",
        "select_all" => "Select All",
        "shortcuts" => "Keyboard Shortcuts",
        "about" => "About Parvaz",
        "back" => "Back",
        "forward" => "Forward",
        "up" => "Parent Folder",
        "sidebar_toggle" => "Sidebar",
        // toolbar / search
        "search" => "Search",
        "search_placeholder" => "Filter this folder…",
        "search_results_placeholder" => "Search in subfolders…",
        "subfolders" => "Subfolders",
        "location_placeholder" => "Enter path or ~/…",
        "view_switch_to_grid" => "Switch to icon view",
        "view_switch_to_list" => "Switch to list view",
        "clear_search" => "Clear search",
        // columns
        "col_name" => "Name",
        "col_size" => "Size",
        "col_type" => "Type",
        "col_original" => "Original location",
        "col_modified" => "Modified",
        // empty / loading states
        "empty_folder" => "This folder is empty",
        "empty_folder_body" => "Create a new folder or paste files here.",
        "no_results" => "No matching files",
        "no_results_body" => "Try a different search term.",
        "columns_no_trash" => "The Trash is not shown in column view.",
        "loading" => "Loading…",
        "loading_failed" => "Could not open this location",
        "trash_empty" => "Trash is empty",
        "trash_empty_body" => "Deleted files will appear here.",
        // preview
        "preview_title" => "Preview",
        "preview_select" => "Select a file to see its preview",
        "preview_folder_hint" => "Folder",
        "preview_kind" => "Kind",
        "preview_size" => "Size",
        "preview_modified" => "Modified",
        "preview_deleted" => "Deleted",
        "preview_location" => "Location",
        "preview_original" => "Original location",
        "preview_contains" => "Contains",
        "preview_symlink" => "Link target",
        "preview_truncated" => "Preview truncated",
        "preview_binary" => "No preview available",
        // dialogs
        "rename_title" => "Rename",
        "rename_body" => "Enter a new name for the selected item:",
        "new_folder_title" => "New Folder",
        "new_folder_body" => "Enter a name for the new folder:",
        "new_file_title" => "New File",
        "new_file_body" => "Enter a name for the new file:",
        "rename_action" => "Rename",
        "create" => "Create",
        "cancel" => "Cancel",
        "ok" => "OK",
        "invalid_name" => "That name isn’t valid.",
        "name_exists" => "An item with that name already exists.",
        "rename_failed" => "Could not rename the item",
        "trash_confirm_title" => "Move to Trash?",
        "delete_confirm_title" => "Delete Permanently?",
        "empty_trash_title" => "Empty Trash?",
        "delete_confirm_body" => "This will permanently delete the selected items. This cannot be undone.",
        "empty_trash_body" => "All items in the Trash will be permanently deleted.",
        "conflict_title" => "Items Already Exist",
        "skip_existing" => "Skip Existing",
        "replace" => "Replace",
        "copy_into_self" => "Cannot copy or move a folder into itself.",
        "move_onto_ancestor" => "Cannot replace a folder that contains the item being moved.",
        "path_copied" => "Path copied",
        "no_terminal" => "No terminal emulator found. Install kitty or set PARVAZ_TERMINAL.",
        "subfolders_tooltip" => "Also search inside subfolders",
        "search_results_tab" => "Search",
        "trash_title" => "Trash",
        "error" => "Something went wrong",
        "operation_failed" => "Operation failed",
        "clipboard_no_files" => "The clipboard does not contain files.",
        "file_not_found" => "That path does not exist.",
        "new_folder_default" => "New Folder",
        "new_file_default" => "Untitled.txt",
        "about_comments" => "A fast, modern file manager for Wayland — free software under GNU GPL v3",
        "about_developer" => "M.M.Azizi",
        // shortcuts window
        "shortcuts_title" => "Keyboard Shortcuts",
        "sc_general" => "General",
        "sc_navigation" => "Navigation",
        "sc_files" => "Files",
        "sc_new_tab_sc" => "New tab",
        "sc_close_tab_sc" => "Close tab",
        "sc_reopen_tab_sc" => "Reopen closed tab",
        "sc_next_tab_sc" => "Next tab",
        "sc_prev_tab_sc" => "Previous tab",
        "sc_location_sc" => "Type a location",
        "sc_search_sc" => "Search / filter",
        "sc_hidden_sc" => "Show hidden files",
        "sc_preview_sc" => "Toggle preview pane",
        "sc_list_sc" => "List view",
        "sc_grid_sc" => "Icon view",
        "sc_columns_sc" => "Column view",
        "sc_sidebar_sc" => "Toggle sidebar",
        "sc_split_sc" => "Toggle split view (two panels)",
        "sc_refresh_sc" => "Refresh",
        "sc_back_sc" => "Go back",
        "sc_forward_sc" => "Go forward",
        "sc_up_sc" => "Go to parent folder",
        "sc_open_sc" => "Open",
        "sc_open_tab_sc" => "Open in new tab",
        "sc_terminal_sc" => "Open terminal here",
        "sc_new_folder_sc" => "New folder",
        "sc_new_file_sc" => "New file",
        "sc_rename_sc" => "Rename",
        "sc_copy_sc" => "Copy",
        "sc_cut_sc" => "Cut",
        "sc_paste_sc" => "Paste",
        "sc_duplicate_sc" => "Duplicate",
        "sc_copy_path_sc" => "Copy path",
        "sc_trash_sc" => "Move to Trash",
        "sc_delete_sc" => "Delete permanently",
        "sc_select_all_sc" => "Select all",
        "sc_shortcuts_sc" => "Show this help",
        "sc_home_sc" => "Go to home folder",
        "sc_properties_sc" => "Show properties",
        "sc_settings_sc" => "Open settings",
        // settings window
        "preferences" => "Preferences",
        "pref_general" => "General",
        "pref_behavior" => "Behavior",
        "pref_views" => "Views",
        "pref_appearance" => "Appearance",
        "pref_theme_group" => "Theme",
        "pref_theme_source" => "Color palette",
        "pref_theme_noctalia" => "Follow Noctalia (live)",
        "pref_theme_dark" => "Built-in dark",
        "pref_theme_light" => "Built-in light",
        "pref_theme_desc" => "Follow Noctalia and update colors live when the wallpaper changes.",
        "pref_language_group" => "Language",
        "pref_language" => "Interface language",
        "pref_lang_system" => "System language",
        "pref_language_desc" => "Changing the language takes effect the next time Parvaz starts.",
        "pref_lang_restart_toast" => "Language saved — restart Parvaz to apply it.",
        "pref_show_hidden" => "Show hidden files",
        "pref_show_hidden_desc" => "Show files and folders whose names begin with a dot.",
        "pref_folders_first" => "Folders before files",
        "pref_folders_first_desc" => "Always keep folders at the top of the list, in every sort order.",
        "pref_single_click" => "Single-click to open",
        "pref_single_click_desc" => "Open files and folders with a single click instead of a double-click.",
        "pref_confirm_trash" => "Confirm before moving to Trash",
        "pref_confirm_trash_desc" => "Ask for confirmation when deleting items with Delete or Move to Trash.",
        "pref_restore_session" => "Restore tabs on startup",
        "pref_restore_session_desc" => "Reopen the tabs and folders that were open when Parvaz last closed.",
        "pref_view_mode" => "View mode",
        "pref_view_mode_desc" => "Switch every open tab between list and icon view.",
        "pref_view_list" => "List",
        "pref_view_grid" => "Icons",
        "pref_view_columns" => "Columns",
        "pref_preview_pane" => "Show preview pane",
        "pref_preview_pane_desc" => "Show file details and content previews beside the file list (F3).",
        "pref_grid_size" => "Icon view size",
        "pref_grid_size_desc" => "Size of the icons in icon view.",
        "pref_grid_small" => "Small",
        "pref_grid_medium" => "Medium",
        "pref_grid_large" => "Large",
        "pref_search_subfolders" => "Search subfolders by default",
        "pref_search_subfolders_desc" => "Automatically include subfolders when you start searching.",
        "pref_tools" => "Files & Tools",
        "pref_terminal_group" => "Terminal",
        "pref_terminal" => "Terminal command",
        "pref_terminal_desc" => "Command for Open Terminal Here (leave empty to auto-detect). PARVAZ_TERMINAL overrides it.",
        "pref_pins_group" => "Sidebar",
        "pref_clear_pins" => "Clear pinned folders",
        "pref_clear_pins_desc" => "Remove all folders pinned to the sidebar.",
        "pref_no_pins" => "No pinned folders",
        "pref_help_group" => "Help",
        "pref_shortcuts" => "Keyboard shortcuts",
        "pref_shortcuts_desc" => "View all keyboard shortcuts (F1).",
        "pref_about" => "About Parvaz",
        "pref_about_desc" => "Version, license and credits.",
        "clear" => "Clear",
        // pinned folders / properties
        "pinned" => "Pinned",
        "pin_sidebar" => "Pin to Sidebar",
        "unpin_sidebar" => "Remove from Sidebar",
        "bookmark_added" => "Pinned to sidebar",
        "bookmark_removed" => "Removed from sidebar",
        "bookmarks_cleared" => "Pinned folders cleared",
        "clear_pins_title" => "Clear pinned folders?",
        "clear_pins_body" => "All pinned folders will be removed from the sidebar. The folders themselves are not affected.",
        "properties" => "Properties…",
        "properties_title" => "Properties",
        "props_name" => "Name",
        "props_size" => "Size",
        "props_total_size" => "Total size",
        "props_total_items" => "Total items",
        "props_calculating" => "Calculating…",
        "props_modified" => "Modified",
        "props_permissions" => "Permissions",
        "props_location" => "Location",
        "props_contains" => "Contains",
        "props_link_target" => "Link target",
        "trash_confirm_body" => "Move the selected items to Trash?",
        "go_home" => "Go to Home Folder",
        // removable devices / partitions
        "mount" => "Mount",
        "unmount" => "Unmount",
        "eject" => "Eject",
        "open_device" => "Open",
        "mount_failed" => "Could not mount the device",
        "unmount_failed" => "Could not unmount the device",
        "unmounted_toast" => "Device unmounted",
        "mount_point" => "Mount point",
        "not_mounted" => "Not mounted — click to mount",
        "device" => "Device",
        // encrypted volumes (LUKS)
        "unlock" => "Unlock",
        "lock" => "Lock",
        "unlock_title" => "Unlock Encrypted Volume",
        "passphrase" => "Passphrase",
        "unlocking_failed" => "Could not unlock the device",
        "locking_failed" => "Could not lock the device",
        "locked_help" => "Encrypted volume — click to unlock",
        "unmount_before_lock" => "Unmount the drive before locking it.",
        "encrypted_volume" => "Encrypted",
        "ejecting" => "Ejecting…",
        "eject_failed" => "Could not eject the device",
        "ejected_toast" => "Device ejected",
        // network connections
        "network" => "Network",
        "local_network" => "Local Network",
        "local_network_subtitle" => "Computers and shared folders on your local network",
        "discovered_services" => "Discovered on your network",
        "saved_connections" => "Saved connections",
        "no_saved_connections" => "No saved servers yet. Use Connect to Server to add one.",
        "scanning_network" => "Scanning…",
        "scanning_network_title" => "Scanning local network…",
        "scanning_network_body" => "Looking for shared computers that advertise SMB, SFTP, FTP or WebDAV on your LAN.",
        "no_lan_services" => "No shared services found",
        "no_lan_services_title" => "No shared computers found",
        "no_lan_services_body" => "Make sure the other devices are on the same network and advertise SMB, SFTP, FTP or WebDAV with Avahi (mDNS). You can still connect directly with Connect to Server.",
        "lan_unavailable" => "Discovery unavailable",
        "lan_unavailable_title" => "Local network discovery is unavailable",
        "lan_unavailable_body" => "Install Avahi (avahi-daemon and avahi-browse) to discover shared computers on your LAN. You can still connect directly with Connect to Server.",
        "lan_scan_failed" => "Network scan failed",
        "lan_scan_failed_title" => "Could not scan the local network",
        "connect_server" => "Connect to Server…",
        "connect_server_title" => "Connect to Server",
        "protocol" => "Protocol",
        "proto_smb" => "SMB / Samba share",
        "proto_sftp" => "SFTP (SSH)",
        "proto_ftp" => "FTP",
        "proto_dav" => "WebDAV (HTTP)",
        "proto_davs" => "WebDAV (HTTPS)",
        "server" => "Server",
        "port_optional" => "Port (optional)",
        "smb_share_optional" => "Share (optional)",
        "remote_path_optional" => "Path (optional)",
        "username_optional" => "Username (optional)",
        "domain_optional" => "Domain (optional)",
        "save_in_sidebar" => "Save in sidebar",
        "password_note" => "Passwords are requested by the system dialog and are not stored by Parvaz.",
        "connect" => "Connect",
        "disconnect" => "Disconnect",
        "edit_connection" => "Edit…",
        "remove_connection" => "Remove",
        "connection_failed" => "Could not connect",
        "disconnect_failed" => "Could not disconnect",
        "connection_removed" => "Connection removed",
        "save_failed" => "Could not save changes",
        "connected_short" => "Connected",
        "not_connected_short" => "Not connected",
        "server_required" => "Enter a server address.",
        "server_invalid" => "The server address contains invalid characters.",
        "port_invalid" => "Port must be a number between 1 and 65535.",
        "proto_summary" => "SMB, SFTP, FTP and WebDAV",
        // undo / redo
        "undo" => "Undo",
        "redo" => "Redo",
        "undone" => "Undone",
        "redone" => "Redone",
        "nothing_to_undo" => "Nothing to undo",
        "nothing_to_redo" => "Nothing to redo",
        "undo_failed" => "Could not undo",
        "redo_failed" => "Could not redo",
        "undo_missing" => "The item is no longer there",
        "undo_not_in_trash" => "The item is no longer in the Trash",
        "sc_undo_sc" => "Undo",
        "sc_redo_sc" => "Redo",
        // archives
        "compress" => "Compress…",
        "compress_title" => "Compress",
        "compress_body" => "Create a ZIP archive of the selected items.",
        "compress_action" => "Compress",
        "extract_here" => "Extract Here",
        "archive_default" => "Archive",
        "archive_unsafe" => "The archive contains an unsafe path and was not extracted",
        "archive_tool_missing" => "Python 3 is required to handle archives",
        "archive_created" => "Archive created",
        "archive_extracted" => "Archive extracted",
                "embedded_terminal" => "Embedded terminal",
        "terminal_cd" => "Terminal: go to current folder",
        "terminal_exited" => "shell exited (F4 to close, reopen to restart)",
        "col_permissions" => "Permissions",
        "col_owner" => "Owner",
        "col_tags" => "Tags",
        "select_invert" => "Invert selection",
        "select_pattern" => "Select by pattern…",
        "select_pattern_hint" => "Use * and ? wildcards, e.g. *.jpg",
        "select" => "Select",
        "tags_rating" => "Tags and rating…",
        "tags_hint" => "Separate tags with commas. Click a star to rate.",
        "tags_placeholder" => "e.g. work, important",
        "known_tags" => "Existing tags",
        "clear_tags" => "Clear",
        "save" => "Save",
        "tags_saved" => "Tags saved",
        "tags" => "Tags",
        "rating" => "Rating",
        "checksum" => "SHA-256 checksum",
        "create_link" => "Create symbolic link",
        "link_suffix" => " - link",
        "link_created" => "Symbolic link created",
        "copy_name" => "Copy file name",
        "names_copied" => "File names copied",
        "indexed_search" => "Search home folder…",
        "indexed_search_hint" => "Search file names in your home folder",
        "indexing" => "Indexing home folder…",
        "tagged_files" => "Tagged files…",
        "no_tags_yet" => "No tags yet. Select files and use Tags and rating.",
        "select_first" => "Select items first",
        "select_file_first" => "Select a file first",
        "close" => "Close",
        "phone" => "Phone",
        "camera" => "Camera",
        "phone_not_mounted" => "Connected by USB, not mounted. Click to mount with MTP/PTP (needs gvfs-mtp or gvfs-gphoto2).",
        "mount_needs_udisks" => "Mounting this device needs udisks2 (udisksctl).",
        "embedded_terminal_unsupported" => "The embedded terminal is not available on this platform. Use the external terminal from the menu.",
_ => "",
    }
}

fn fa(key: &str) -> &'static str {
    match key {
        "places" => "جاها",
        "devices" => "دستگاه‌ها",
        "home" => "خانه",
        "desktop" => "میزکار",
        "documents" => "مدارک",
        "downloads" => "دانلودها",
        "pictures" => "تصاویر",
        "music" => "موسیقی",
        "videos" => "ویدیوها",
        "trash" => "زباله‌دان",
        "computer" => "این رایانه",
        "folders" => "پوشه‌ها",
        "drives" => "درایوها و پارتیشن‌ها",
        "removable_devices" => "درایوهای جداشدنی",
        "optical_drives" => "درایوهای نوری",
        "phones_cameras" => "تلفن‌ها و دوربین‌ها",
        "network_locations" => "مکان‌های شبکه",
        "other_devices" => "دستگاه‌های دیگر",
        "no_devices" => "هیچ درایو یا دستگاهی یافت نشد",
        "no_devices_body" => "برای دیدن اینجا، حافظهٔ USB یا تلفنی وصل کنید یا اشتراک شبکه‌ای را متصل کنید.",
        "pc_subtitle" => "درایوها، پارتیشن‌ها، تلفن‌ها و مکان‌های شبکه",
        "not_mounted_short" => "متصل نیست",
        "open" => "باز کردن",
        "open_with" => "باز کردن با…",
        "open_with_title" => "باز کردن با",
        "open_with_choose" => "برای گشودن این پرونده برنامه‌ای برگزینید:",
        "always_use_app" => "همیشه برای این گونهٔ پرونده از همین برنامه استفاده کن",
        "default_app" => "پیش‌فرض",
        "open_with_no_apps" => "هیچ برنامه‌ای برای گشودن این گونهٔ پرونده ثبت نشده است.",
        "open_with_failed" => "گشودن با برنامهٔ گزیده‌شده ممکن نشد",
        "open_with_default_failed" => "تعیین برنامهٔ پیش‌فرض ممکن نشد",
        "open_new_tab" => "باز کردن در زبانهٔ جدید",
        "open_terminal" => "باز کردن ترمینال اینجا",
        "copy" => "رونوشت",
        "cut" => "بریدن",
        "paste" => "چسباندن",
        "copy_path" => "رونوشت مسیر",
        "duplicate" => "تکثیر",
        "rename" => "تغییر نام…",
        "batch_rename" => "تغییر نام گروهی…",
        "batch_rename_title" => "تغییر نام گروهی",
        "batch_rename_action" => "تغییر نام همه",
        "batch_rename_duplicate" => "دو مورد با نام یکسان نهایی می‌شوند.",
        "copy_to" => "رونوشت به…",
        "move_to" => "انتقال به…",
        "copy_here" => "اینجا رونوشت شود",
        "move_here" => "اینجا منتقل شود",
        "move_to_trash" => "انتقال به زباله‌دان",
        "delete_permanently" => "حذف همیشگی…",
        "restore" => "بازگردانی",
        "empty_trash" => "خالی کردن زباله‌دان…",
        "new_folder" => "پوشهٔ تازه…",
        "new_file" => "پروندهٔ تازه…",
        "new_tab" => "زبانهٔ تازه",
        "close_tab" => "بستن زبانه",
        "reopen_tab" => "بازکردن زبانهٔ بسته‌شده",
        "toggle_hidden" => "نمایش پرونده‌های نهان",
        "hide_hidden" => "پنهان‌کردن پرونده‌های نهان",
        "toggle_preview" => "نمایش/پنهان‌کردن پیش‌نمایش",
        "toggle_split" => "نمای دوپنله (دو پنل)",
        "view_list" => "نمای فهرست",
        "view_grid" => "نمای شمایلی",
        "view_columns" => "نمای ستونی",
        "view_toggle" => "حالت نما",
        "show_hidden" => "نمایش پرونده‌های نهان",
        "main_menu" => "فهرست اصلی",
        "pref_view_defaults" => "پیش‌فرض‌های نما",
        "sc_embedded_terminal_sc" => "ترمینال داخلی",
        "sc_indexed_search_sc" => "جستجوی ایندکس‌شده",
        "sc_tags_sc" => "برچسب و امتیاز",
        "sc_select_invert_sc" => "وارونه‌کردن گزیده",
        "sc_select_pattern_sc" => "گزینش بر پایهٔ الگو",
        "sort_by" => "چیدمان بر پایهٔ",
        "sort_name" => "نام",
        "sort_size" => "اندازه",
        "sort_type" => "گونه",
        "sort_modified" => "تغییر",
        "sort_reverse" => "وارونه‌کردن ترتیب",
        "refresh" => "نوسازی",
        "select_all" => "گزیدن همه",
        "shortcuts" => "کلیدهای میان‌بر",
        "about" => "دربارهٔ پرواز",
        "back" => "بازگشت",
        "forward" => "پیش‌روی",
        "up" => "پوشهٔ بالاتر",
        "sidebar_toggle" => "کناربرگ",
        "search" => "جستجو",
        "search_placeholder" => "پالایش این پوشه…",
        "search_results_placeholder" => "جستجو در زیرپوشه‌ها…",
        "subfolders" => "زیرپوشه‌ها",
        "location_placeholder" => "نشانی یا ‎~/…‎ را بنویسید",
        "view_switch_to_grid" => "رفتن به نمای شمایلی",
        "view_switch_to_list" => "رفتن به نمای فهرست",
        "clear_search" => "پاک‌کردن جستجو",
        "col_name" => "نام",
        "col_size" => "اندازه",
        "col_type" => "گونه",
        "col_original" => "جایگاه اصلی",
        "col_modified" => "تغییر",
        "empty_folder" => "این پوشه خالی است",
        "empty_folder_body" => "پوشهٔ تازه بسازید یا پرونده‌ای اینجا بچسبانید.",
        "no_results" => "پروندهٔ هم‌خوانی پیدا نشد",
        "no_results_body" => "واژهٔ دیگری را بیازمایید.",
        "columns_no_trash" => "زباله‌دان در نمای ستونی نشان داده نمی‌شود.",
        "loading" => "بارگذاری…",
        "loading_failed" => "گشودن این جا ممکن نشد",
        "trash_empty" => "زباله‌دان خالی است",
        "trash_empty_body" => "پرونده‌های حذف‌شده اینجا پدیدار خواهند شد.",
        "preview_title" => "پیش‌نمایش",
        "preview_select" => "برای دیدن پیش‌نمایش، پرونده‌ای را بگزینید",
        "preview_folder_hint" => "پوشه",
        "preview_kind" => "گونه",
        "preview_size" => "اندازه",
        "preview_modified" => "تغییر",
        "preview_deleted" => "حذف",
        "preview_location" => "جایگاه",
        "preview_original" => "جایگاه اصلی",
        "preview_contains" => "دربردارنده",
        "preview_symlink" => "هدف پیوند",
        "preview_truncated" => "پیش‌نمایش کوتاه شد",
        "preview_binary" => "پیش‌نمایشی در دسترس نیست",
        "rename_title" => "تغییر نام",
        "rename_body" => "نام تازه را برای مورد گزیده‌شده بنویسید:",
        "new_folder_title" => "پوشهٔ تازه",
        "new_folder_body" => "نامی برای پوشهٔ تازه بنویسید:",
        "new_file_title" => "پروندهٔ تازه",
        "new_file_body" => "نامی برای پروندهٔ تازه بنویسید:",
        "rename_action" => "تغییر نام",
        "create" => "ساختن",
        "cancel" => "بی‌خیال",
        "ok" => "باشه",
        "invalid_name" => "این نام پذیرفتنی نیست.",
        "name_exists" => "موردی با این نام از پیش هست.",
        "rename_failed" => "تغییر نام انجام نشد",
        "trash_confirm_title" => "انتقال به زباله‌دان؟",
        "delete_confirm_title" => "حذف همیشگی؟",
        "empty_trash_title" => "خالی‌کردن زباله‌دان؟",
        "delete_confirm_body" => "این کار موارد گزیده‌شده را برای همیشه پاک می‌کند و بازگشتی ندارد.",
        "empty_trash_body" => "همهٔ موارد زباله‌دان برای همیشه پاک خواهند شد.",
        "conflict_title" => "موارد از پیش موجودند",
        "skip_existing" => "نادیده‌گرفتن موجودها",
        "replace" => "جایگزینی",
        "copy_into_self" => "پوشه را نمی‌توان درون خودش رونوشت یا جابه‌جا کرد.",
        "move_onto_ancestor" => "پوشه‌ای که آیتم در حال جابه‌جایی را در خود دارد نمی‌تواند جایگزین شود.",
        "path_copied" => "نشانی رونوشت شد",
        "no_terminal" => "ترمینالی پیدا نشد. kitty را نصب کنید یا PARVAZ_TERMINAL را تنظیم کنید.",
        "subfolders_tooltip" => "جستجو در زیرپوشه‌ها هم انجام شود",
        "search_results_tab" => "جستجو",
        "trash_title" => "زباله‌دان",
        "error" => "خطایی رخ داد",
        "operation_failed" => "انجام کار ممکن نشد",
        "clipboard_no_files" => "در حافظه چیزی جز پرونده نیست.",
        "file_not_found" => "چنین نشانی‌ای وجود ندارد.",
        "new_folder_default" => "پوشهٔ تازه",
        "new_file_default" => "بی‌نام.txt",
        "about_comments" => "پرونده‌گردان تندرو و امروزی برای وایلند — نرم‌افزار آزاد زیر پروانهٔ GNU GPL v3",
        "about_developer" => "M.M.Azizi",
        "shortcuts_title" => "کلیدهای میان‌بر",
        "sc_general" => "همگانی",
        "sc_navigation" => "جابه‌جایی",
        "sc_files" => "پرونده‌ها",
        "sc_new_tab_sc" => "زبانهٔ تازه",
        "sc_close_tab_sc" => "بستن زبانه",
        "sc_reopen_tab_sc" => "بازکردن زبانهٔ بسته‌شده",
        "sc_next_tab_sc" => "زبانهٔ بعدی",
        "sc_prev_tab_sc" => "زبانهٔ پیشین",
        "sc_location_sc" => "نوشتن نشانی",
        "sc_search_sc" => "جستجو / پالایش",
        "sc_hidden_sc" => "نمایش پرونده‌های نهان",
        "sc_preview_sc" => "نمایش/پنهان‌کردن پیش‌نمایش",
        "sc_list_sc" => "نمای فهرست",
        "sc_grid_sc" => "نمای شمایلی",
        "sc_columns_sc" => "نمای ستونی",
        "sc_sidebar_sc" => "کناربرگ",
        "sc_split_sc" => "نمای دوپنله (باز/بسته کردن پنل دوم)",
        "sc_refresh_sc" => "نوسازی",
        "sc_back_sc" => "بازگشت",
        "sc_forward_sc" => "پیش‌روی",
        "sc_up_sc" => "پوشهٔ بالاتر",
        "sc_open_sc" => "باز کردن",
        "sc_open_tab_sc" => "باز کردن در زبانهٔ تازه",
        "sc_terminal_sc" => "ترمینال اینجا",
        "sc_new_folder_sc" => "پوشهٔ تازه",
        "sc_new_file_sc" => "پروندهٔ تازه",
        "sc_rename_sc" => "تغییر نام",
        "sc_copy_sc" => "رونوشت",
        "sc_cut_sc" => "بریدن",
        "sc_paste_sc" => "چسباندن",
        "sc_duplicate_sc" => "تکثیر",
        "sc_copy_path_sc" => "رونوشت مسیر",
        "sc_trash_sc" => "انتقال به زباله‌دان",
        "sc_delete_sc" => "حذف همیشگی",
        "sc_select_all_sc" => "گزیدن همه",
        "sc_shortcuts_sc" => "نمایش این راهنما",
        "sc_home_sc" => "رفتن به پوشهٔ خانه",
        "sc_properties_sc" => "نمایش ویژگی‌ها",
        "sc_settings_sc" => "باز کردن تنظیمات",
        "preferences" => "تنظیمات",
        "pref_general" => "عمومی",
        "pref_behavior" => "رفتار",
        "pref_views" => "نماها",
        "pref_appearance" => "ظاهر",
        "pref_theme_group" => "پوسته",
        "pref_theme_source" => "پوستهٔ رنگ",
        "pref_theme_noctalia" => "هم‌گام با Noctalia (زنده)",
        "pref_theme_dark" => "تیرهٔ درون‌ساخت",
        "pref_theme_light" => "روشن درون‌ساخت",
        "pref_theme_desc" => "هم‌گام با Noctalia؛ با تغییر پس‌زمینه، رنگ‌ها بی‌درنگ به‌روز می‌شوند.",
        "pref_language_group" => "زبان",
        "pref_language" => "زبان رابط",
        "pref_lang_system" => "زبان سیستم",
        "pref_language_desc" => "تغییر زبان با اجرای بعدی پرواز اعمال می‌شود.",
        "pref_lang_restart_toast" => "زبان ذخیره شد — برای اعمال، پرواز را دوباره اجرا کنید.",
        "pref_show_hidden" => "نمایش پرونده‌های نهان",
        "pref_show_hidden_desc" => "پرونده‌ها و پوشه‌هایی که نامشان با نقطه آغاز می‌شود نمایش داده شوند.",
        "pref_folders_first" => "پوشه‌ها پیش از پرونده‌ها",
        "pref_folders_first_desc" => "پوشه‌ها همیشه در بالای فهرست بمانند، در هر ترتیب.",
        "pref_single_click" => "باز کردن با یک کلیک",
        "pref_single_click_desc" => "پرونده‌ها و پوشه‌ها با یک کلیک باز شوند، نه دو کلیک.",
        "pref_confirm_trash" => "تأیید پیش از انتقال به زباله‌دان",
        "pref_confirm_trash_desc" => "هنگام حذف با Delete یا انتقال به زباله‌دان، تأیید بگیر.",
        "pref_restore_session" => "بازگرداندن زبانه‌ها هنگام اجرا",
        "pref_restore_session_desc" => "زبانه‌ها و پوشه‌هایی که هنگام بستن پرواز باز بودند دوباره باز شوند.",
        "pref_view_mode" => "حالت نما",
        "pref_view_mode_desc" => "همهٔ زبانه‌های باز میان نمای فهرست و شمایلی جابه‌جا شوند.",
        "pref_view_list" => "فهرست",
        "pref_view_grid" => "شمایلی",
        "pref_view_columns" => "ستونی",
        "pref_preview_pane" => "نمایش پیش‌نمایش",
        "pref_preview_pane_desc" => "جزئیات و پیش‌نمایش محتوای پرونده کنار فهرست نمایش داده شود (F3).",
        "pref_grid_size" => "اندازهٔ نمای شمایلی",
        "pref_grid_size_desc" => "اندازهٔ شمایل‌ها در نمای شمایلی.",
        "pref_grid_small" => "کوچک",
        "pref_grid_medium" => "متوسط",
        "pref_grid_large" => "بزرگ",
        "pref_search_subfolders" => "جستجو در زیرپوشه‌ها به‌طور پیش‌فرض",
        "pref_search_subfolders_desc" => "هنگام آغاز جستجو، زیرپوشه‌ها خودکار در جستجو بیایند.",
        "pref_tools" => "پرونده‌ها و ابزارها",
        "pref_terminal_group" => "پایانه",
        "pref_terminal" => "فرمان پایانه",
        "pref_terminal_desc" => "فرمان «باز کردن پایانه در اینجا» (خالی = شناسایی خودکار). متغیر PARVAZ_TERMINAL اولویت دارد.",
        "pref_pins_group" => "کناربرگ",
        "pref_clear_pins" => "پاک‌کردن پوشه‌های نشان‌شده",
        "pref_clear_pins_desc" => "همهٔ پوشه‌های نشان‌شده در کناربرگ برداشته شوند.",
        "pref_no_pins" => "پوشهٔ نشان‌شده‌ای نیست",
        "pref_help_group" => "راهنما",
        "pref_shortcuts" => "کلیدهای میان‌بر",
        "pref_shortcuts_desc" => "دیدن همهٔ کلیدهای میان‌بر (F1).",
        "pref_about" => "دربارهٔ پرواز",
        "pref_about_desc" => "نسخه، پروانه و سازندگان.",
        "clear" => "پاک‌کردن",
        "pinned" => "نشان‌شده‌ها",
        "pin_sidebar" => "نشان‌کردن در کناربرگ",
        "unpin_sidebar" => "برداشتن از کناربرگ",
        "bookmark_added" => "در کناربرگ نشان شد",
        "bookmark_removed" => "از کناربرگ برداشته شد",
        "bookmarks_cleared" => "پوشه‌های نشان‌شده پاک شدند",
        "clear_pins_title" => "پاک‌کردن پوشه‌های نشان‌شده؟",
        "clear_pins_body" => "همهٔ پوشه‌های نشان‌شده از کناربرگ برداشته می‌شوند؛ به خود پوشه‌ها آسیبی نمی‌رسد.",
        "properties" => "ویژگی‌ها…",
        "properties_title" => "ویژگی‌ها",
        "props_name" => "نام",
        "props_size" => "اندازه",
        "props_total_size" => "اندازهٔ کل",
        "props_total_items" => "مجموع موارد",
        "props_calculating" => "در حال محاسبه…",
        "props_modified" => "تغییر",
        "props_permissions" => "مجوزها",
        "props_location" => "جایگاه",
        "props_contains" => "دربردارنده",
        "props_link_target" => "هدف پیوند",
        "trash_confirm_body" => "موارد گزیده‌شده به زباله‌دان منتقل شوند؟",
        "go_home" => "رفتن به پوشهٔ خانه",
        // removable devices / partitions
        "mount" => "اتصال",
        "unmount" => "قطع اتصال",
        "eject" => "خارج کردن",
        "open_device" => "باز کردن",
        "mount_failed" => "اتصال دستگاه ممکن نشد",
        "unmount_failed" => "قطع اتصال دستگاه ممکن نشد",
        "unmounted_toast" => "اتصال دستگاه قطع شد",
        "mount_point" => "نقطهٔ اتصال",
        "not_mounted" => "متصل نیست — برای اتصال کلیک کنید",
        "device" => "دستگاه",
        // encrypted volumes (LUKS)
        "unlock" => "باز کردن قفل",
        "lock" => "قفل کردن",
        "unlock_title" => "باز کردن قفل حجم رمزنگاری‌شده",
        "passphrase" => "گذرواژه",
        "unlocking_failed" => "باز کردن قفل دستگاه ممکن نشد",
        "locking_failed" => "قفل کردن دستگاه ممکن نشد",
        "locked_help" => "حجم رمزنگاری‌شده — برای باز کردن قفل کلیک کنید",
        "unmount_before_lock" => "پیش از قفل کردن، اتصال درایو را قطع کنید.",
        "encrypted_volume" => "رمزنگاری‌شده",
        "ejecting" => "در حال خارج کردن…",
        "eject_failed" => "خارج کردن دستگاه ممکن نشد",
        "ejected_toast" => "دستگاه خارج شد",
        // network connections
        "network" => "شبکه",
        "local_network" => "شبکهٔ محلی",
        "local_network_subtitle" => "رایانه‌ها و پوشه‌های اشتراکی در شبکهٔ محلی شما",
        "discovered_services" => "کشف‌شده در شبکهٔ شما",
        "saved_connections" => "اتصال‌های ذخیره‌شده",
        "no_saved_connections" => "هنوز سروری ذخیره نشده است. برای افزودن، از «اتصال به سرور…» استفاده کنید.",
        "scanning_network" => "در حال بررسی…",
        "scanning_network_title" => "در حال بررسی شبکهٔ محلی…",
        "scanning_network_body" => "در جستجوی رایانه‌های اشتراکی هستیم که SMB، SFTP، FTP یا WebDAV را در شبکهٔ محلی اعلام می‌کنند.",
        "no_lan_services" => "سرویس اشتراکی یافت نشد",
        "no_lan_services_title" => "رایانهٔ اشتراکی یافت نشد",
        "no_lan_services_body" => "مطمئن شوید دستگاه‌های دیگر در همان شبکه هستند و SMB، SFTP، FTP یا WebDAV را با Avahi (mDNS) اعلام می‌کنند. همچنان می‌توانید با «اتصال به سرور…» مستقیم وصل شوید.",
        "lan_unavailable" => "کشف شبکه در دسترس نیست",
        "lan_unavailable_title" => "کشف شبکهٔ محلی در دسترس نیست",
        "lan_unavailable_body" => "برای کشف رایانه‌های اشتراکی در شبکهٔ محلی، Avahi (بسته‌های avahi-daemon و avahi-browse) را نصب کنید. همچنان می‌توانید با «اتصال به سرور…» مستقیم وصل شوید.",
        "lan_scan_failed" => "بررسی شبکه ناموفق بود",
        "lan_scan_failed_title" => "بررسی شبکهٔ محلی ممکن نشد",
        "connect_server" => "اتصال به سرور…",
        "connect_server_title" => "اتصال به سرور",
        "protocol" => "پروتکل",
        "proto_smb" => "SMB / اشتراک سامبا",
        "proto_sftp" => "SFTP (SSH)",
        "proto_ftp" => "FTP",
        "proto_dav" => "WebDAV (HTTP)",
        "proto_davs" => "WebDAV (HTTPS)",
        "server" => "سرور",
        "port_optional" => "درگاه (اختیاری)",
        "smb_share_optional" => "اشتراک (اختیاری)",
        "remote_path_optional" => "مسیر (اختیاری)",
        "username_optional" => "نام کاربری (اختیاری)",
        "domain_optional" => "دامنه (اختیاری)",
        "save_in_sidebar" => "ذخیره در کناربرگ",
        "password_note" => "گذرواژه با پنجرهٔ سیستم پرسیده می‌شود و در پرواز ذخیره نمی‌شود.",
        "connect" => "اتصال",
        "disconnect" => "قطع اتصال",
        "edit_connection" => "ویرایش…",
        "remove_connection" => "حذف",
        "connection_failed" => "اتصال ممکن نشد",
        "disconnect_failed" => "قطع اتصال ممکن نشد",
        "connection_removed" => "اتصال حذف شد",
        "save_failed" => "ذخیرهٔ تغییرات ممکن نشد",
        "connected_short" => "متصل",
        "not_connected_short" => "متصل نیست",
        "server_required" => "نشانی سرور را وارد کنید.",
        "server_invalid" => "نشانی سرور نویسهٔ نامعتبر دارد.",
        "port_invalid" => "درگاه باید عددی بین ۱ تا ۶۵۵۳۵ باشد.",
        "proto_summary" => "SMB، SFTP، FTP و WebDAV",
        // undo / redo
        "undo" => "واگرد",
        "redo" => "ازنو",
        "undone" => "واگرد شد",
        "redone" => "ازنو انجام شد",
        "nothing_to_undo" => "چیزی برای واگرد نیست",
        "nothing_to_redo" => "چیزی برای ازنو نیست",
        "undo_failed" => "واگرد ممکن نشد",
        "redo_failed" => "ازنو ممکن نشد",
        "undo_missing" => "این مورد دیگر سر جایش نیست",
        "undo_not_in_trash" => "این مورد دیگر در زباله‌دان نیست",
        "sc_undo_sc" => "واگرد",
        "sc_redo_sc" => "ازنو",
        // archives
        "compress" => "فشرده‌سازی…",
        "compress_title" => "فشرده‌سازی",
        "compress_body" => "از موارد گزیده‌شده یک بایگانی ZIP ساخته شود.",
        "compress_action" => "فشرده‌سازی",
        "extract_here" => "استخراج در همین پوشه",
        "archive_default" => "بایگانی",
        "archive_unsafe" => "بایگانی مسیر ناامن دارد و استخراج نشد",
        "archive_tool_missing" => "برای کار با بایگانی‌ها پایتون ۳ لازم است",
        "archive_created" => "بایگانی ساخته شد",
        "archive_extracted" => "بایگانی استخراج شد",
                "embedded_terminal" => "پایانهٔ داخلی",
        "terminal_cd" => "پایانه: رفتن به پوشهٔ فعلی",
        "terminal_exited" => "پوسته بسته شد (F4 برای بستن)",
        "col_permissions" => "مجوزها",
        "col_owner" => "مالک",
        "col_tags" => "برچسب‌ها",
        "select_invert" => "وارونه کردن انتخاب",
        "select_pattern" => "انتخاب با الگو…",
        "select_pattern_hint" => "از * و ? استفاده کنید، مثلاً ‎*.jpg",
        "select" => "انتخاب",
        "tags_rating" => "برچسب و امتیاز…",
        "tags_hint" => "برچسب‌ها را با ویرگول جدا کنید. برای امتیاز روی ستاره بزنید.",
        "tags_placeholder" => "مثلاً کار، مهم",
        "known_tags" => "برچسب‌های موجود",
        "clear_tags" => "پاک کردن",
        "save" => "ذخیره",
        "tags_saved" => "برچسب‌ها ذخیره شد",
        "tags" => "برچسب‌ها",
        "rating" => "امتیاز",
        "checksum" => "جمع‌آزمای SHA-256",
        "create_link" => "ساخت پیوند نمادین",
        "link_suffix" => " - پیوند",
        "link_created" => "پیوند نمادین ساخته شد",
        "copy_name" => "رونوشت نام فایل",
        "names_copied" => "نام فایل‌ها رونوشت شد",
        "indexed_search" => "جست‌وجو در پوشهٔ خانه…",
        "indexed_search_hint" => "جست‌وجوی نام فایل‌ها در پوشهٔ خانه",
        "indexing" => "در حال نمایه‌سازی پوشهٔ خانه…",
        "tagged_files" => "فایل‌های برچسب‌دار…",
        "no_tags_yet" => "هنوز برچسبی نیست. فایل‌ها را انتخاب کنید و «برچسب و امتیاز» را بزنید.",
        "select_first" => "اول موردی را انتخاب کنید",
        "select_file_first" => "اول یک فایل را انتخاب کنید",
        "close" => "بستن",
        "phone" => "گوشی",
        "camera" => "دوربین",
        "phone_not_mounted" => "با کابل وصل است ولی سوار نشده. برای سوار کردن با MTP/PTP کلیک کنید (به gvfs-mtp یا gvfs-gphoto2 نیاز دارد).",
        "mount_needs_udisks" => "سوار کردن این دستگاه به udisks2 ‏(udisksctl) نیاز دارد.",
        "embedded_terminal_unsupported" => "پایانهٔ داخلی روی این سیستم‌عامل در دسترس نیست. از پایانهٔ بیرونی در منو استفاده کنید.",
_ => "",
    }
}

// ---------------------------------------------------------------------------
// Dynamic phrases
// ---------------------------------------------------------------------------

pub fn n_items(n: usize) -> String {
    match lang() {
        Lang::En => if n == 1 { "1 item".into() } else { format!("{n} items") },
        Lang::Fa => format!("{n} مورد"),
    }
}

pub fn n_selected(n: usize) -> String {
    match lang() {
        Lang::En => if n == 1 { "1 selected".into() } else { format!("{n} selected") },
        Lang::Fa => format!("{n} گزیده"),
    }
}

pub fn n_in_folder(n: usize) -> String {
    match lang() {
        Lang::En => if n == 1 { "1 item".into() } else { format!("{n} items") },
        Lang::Fa => format!("{n} مورد"),
    }
}

pub fn n_results(n: usize) -> String {
    match lang() {
        Lang::En => if n == 1 { "1 result".into() } else { format!("{n} results") },
        Lang::Fa => format!("{n} نتیجه"),
    }
}

pub fn free_space(text: &str) -> String {
    match lang() {
        Lang::En => format!("{text} free"),
        Lang::Fa => format!("{text} آزاد"),
    }
}

pub fn space_summary(free: &str, total: &str) -> String {
    match lang() {
        Lang::En => format!("{free} free of {total}"),
        Lang::Fa => format!("{free} آزاد از {total}"),
    }
}

pub fn used_percent(pct: u8) -> String {
    match lang() {
        Lang::En => format!("{pct}% used"),
        Lang::Fa => format!("{pct}٪ استفاده‌شده"),
    }
}

pub fn devices_count(n: usize) -> String {
    match lang() {
        Lang::En => if n == 1 { "1 device".into() } else { format!("{n} devices") },
        Lang::Fa => format!("{n} دستگاه"),
    }
}

pub fn lan_services_found(n: usize) -> String {
    match lang() {
        Lang::En => if n == 1 { "1 service found".into() } else { format!("{n} services found") },
        Lang::Fa => format!("{n} سرویس یافت شد"),
    }
}

pub fn selected_details(n: usize, bytes: &str) -> String {
    match lang() {
        Lang::En => format!("{n} selected ({bytes})"),
        Lang::Fa => format!("{n} گزیده ({bytes})"),
    }
}

pub fn copied(n: usize) -> String {
    match lang() {
        Lang::En => if n == 1 { "Copied 1 item".into() } else { format!("Copied {n} items") },
        Lang::Fa => format!("{n} مورد رونوشت شد"),
    }
}

pub fn moved(n: usize) -> String {
    match lang() {
        Lang::En => if n == 1 { "Moved 1 item".into() } else { format!("Moved {n} items") },
        Lang::Fa => format!("{n} مورد جابه‌جا شد"),
    }
}

pub fn trashed(n: usize) -> String {
    match lang() {
        Lang::En => if n == 1 { "Moved 1 item to Trash".into() } else { format!("Moved {n} items to Trash") },
        Lang::Fa => format!("{n} مورد به زباله‌دان رفت"),
    }
}

pub fn deleted(n: usize) -> String {
    match lang() {
        Lang::En => if n == 1 { "Deleted 1 item".into() } else { format!("Deleted {n} items") },
        Lang::Fa => format!("{n} مورد برای همیشه پاک شد"),
    }
}

pub fn restored(n: usize) -> String {
    match lang() {
        Lang::En => if n == 1 { "Restored 1 item".into() } else { format!("Restored {n} items") },
        Lang::Fa => format!("{n} مورد بازگردانده شد"),
    }
}

pub fn renamed(n: usize) -> String {
    match lang() {
        Lang::En => if n == 1 { "Renamed 1 item".into() } else { format!("Renamed {n} items") },
        Lang::Fa => format!("{n} مورد تغییر نام یافت"),
    }
}

pub fn empty_trash_done() -> String {
    match lang() {
        Lang::En => "Trash emptied".into(),
        Lang::Fa => "زباله‌دان خالی شد".into(),
    }
}

pub fn op_cancelled() -> String {
    match lang() {
        Lang::En => "Operation cancelled".into(),
        Lang::Fa => "کار نیمه‌کاره ماند".into(),
    }
}

pub fn loading_folder_name() -> &'static str {
    match lang() {
        Lang::En => "Loading",
        Lang::Fa => "بارگذاری",
    }
}

pub fn searching_status() -> &'static str {
    match lang() {
        Lang::En => "Searching…",
        Lang::Fa => "جستجو…",
    }
}

pub fn preview_contains(n: usize) -> String {
    match lang() {
        Lang::En => n_in_folder(n),
        Lang::Fa => format!("{n} مورد"),
    }
}

pub fn trash_count(n: usize) -> String {
    match lang() {
        Lang::En => if n == 1 { "1 item in Trash".into() } else { format!("{n} items in Trash") },
        Lang::Fa => format!("{n} مورد در زباله‌دان"),
    }
}

pub fn window_title(tab_title: &str) -> String {
    match lang() {
        Lang::En => format!("{tab_title} — Parvaz"),
        Lang::Fa => format!("{tab_title} — پرواز"),
    }
}

pub fn n_of_m(visible: usize, total: usize) -> String {
    match lang() {
        Lang::En => format!("{visible} of {total} items"),
        Lang::Fa => format!("{visible} از {total} مورد"),
    }
}

pub fn search_truncated_note(limit: usize) -> String {
    match lang() {
        Lang::En => format!("first {limit} results"),
        Lang::Fa => format!("{limit} نتیجهٔ نخست"),
    }
}

pub fn folders_files(folders: usize, files: usize) -> String {
    match lang() {
        Lang::En => {
            let f = if folders == 1 { "1 folder".to_string() } else { format!("{folders} folders") };
            let g = if files == 1 { "1 file".to_string() } else { format!("{files} files") };
            format!("{f} · {g}")
        }
        Lang::Fa => format!("{folders} پوشه · {files} پرونده"),
    }
}

pub fn mounting(label: &str) -> String {
    match lang() {
        Lang::En => format!("Mounting {label}…"),
        Lang::Fa => format!("در حال اتصال {label}…"),
    }
}

pub fn unmounting(label: &str) -> String {
    match lang() {
        Lang::En => format!("Unmounting {label}…"),
        Lang::Fa => format!("در حال قطع اتصال {label}…"),
    }
}

pub fn device_mounted(label: &str) -> String {
    match lang() {
        Lang::En => format!("Mounted {label}"),
        Lang::Fa => format!("«{label}» متصل شد"),
    }
}

pub fn mounted_at(path: &str) -> String {
    match lang() {
        Lang::En => format!("Mounted at {path}"),
        Lang::Fa => format!("متصل در {path}"),
    }
}

pub fn unlocking(label: &str) -> String {
    match lang() {
        Lang::En => format!("Unlocking {label}…"),
        Lang::Fa => format!("در حال باز کردن قفل {label}…"),
    }
}

pub fn locking(label: &str) -> String {
    match lang() {
        Lang::En => format!("Locking {label}…"),
        Lang::Fa => format!("در حال قفل کردن {label}…"),
    }
}

pub fn unlocked(label: &str) -> String {
    match lang() {
        Lang::En => format!("Unlocked {label}"),
        Lang::Fa => format!("قفل «{label}» باز شد"),
    }
}

pub fn locked_device(label: &str) -> String {
    match lang() {
        Lang::En => format!("Locked {label}"),
        Lang::Fa => format!("«{label}» قفل شد"),
    }
}

pub fn unlock_prompt(label: &str) -> String {
    match lang() {
        Lang::En => format!("Enter the passphrase to unlock “{label}”."),
        Lang::Fa => format!("برای باز کردن قفل «{label}» گذرواژه را وارد کنید."),
    }
}

pub fn connecting_to(label: &str) -> String {
    match lang() {
        Lang::En => format!("Connecting to {label}…"),
        Lang::Fa => format!("در حال اتصال به {label}…"),
    }
}

pub fn connected_to(label: &str) -> String {
    match lang() {
        Lang::En => format!("Connected to {label}"),
        Lang::Fa => format!("به «{label}» متصل شد"),
    }
}

pub fn disconnected_from(label: &str) -> String {
    match lang() {
        Lang::En => format!("Disconnected from {label}"),
        Lang::Fa => format!("اتصال از «{label}» قطع شد"),
    }
}

/// "LUKS (locked)" / "LUKS (قفل‌شده)" without duplicating the hint text.
pub fn locked_volume(hint: &str) -> String {
    match lang() {
        Lang::En => format!("{hint} (locked)"),
        Lang::Fa => format!("{hint} (قفل‌شده)"),
    }
}

pub fn conflict_body(n: usize) -> String {
    match lang() {
        Lang::En => {
            if n == 1 {
                "1 item with the same name already exists in the destination. What would you like to do?".into()
            } else {
                format!("{n} items with the same name already exist in the destination. What would you like to do?")
            }
        }
        Lang::Fa => format!("{n} مورد با همین نام از پیش در مقصد هست. چه می‌خواهید بکنید؟"),
    }
}

pub fn selected_count(n: usize) -> String {
    match lang() {
        Lang::En => format!("{n} selected"),
        Lang::Fa => format!("{n} مورد انتخاب شد"),
    }
}

pub fn indexed_count(n: usize) -> String {
    match lang() {
        Lang::En => format!("{n} items indexed"),
        Lang::Fa => format!("{n} مورد نمایه شد"),
    }
}
