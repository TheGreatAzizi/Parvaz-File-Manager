// SPDX-License-Identifier: GPL-3.0-or-later
//! "This PC" overview: quick folders, drives, partitions, phones, cameras
//! and network mounts in one card-based page, with capacity/free-space bars.

use crate::app::AppState;
use crate::devices::{self, Device};
use crate::i18n;
use crate::model::{self, Location};
use crate::network::{self, LanState, NetworkConnection};
use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;
use libadwaita as adw;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

pub struct Overview {
    pub widget: gtk::ScrolledWindow,
    content: gtk::Box,
    app: Weak<AppState>,
    device_count: Cell<usize>,
}

impl Overview {
    pub fn new(app: Weak<AppState>) -> Rc<Self> {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 20);
        content.add_css_class("parvaz-overview");
        content.set_margin_top(26);
        content.set_margin_bottom(28);
        content.set_margin_start(28);
        content.set_margin_end(28);
        content.set_valign(gtk::Align::Start);

        let clamp = adw::Clamp::new();
        clamp.set_maximum_size(1120);
        clamp.set_tightening_threshold(820);
        clamp.set_hexpand(true);
        clamp.set_child(Some(&content));

        let widget = gtk::ScrolledWindow::new();
        widget.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        widget.set_hexpand(true);
        widget.set_vexpand(true);
        widget.add_css_class("parvaz-overview-scroll");
        widget.set_child(Some(&clamp));

        Rc::new(Self {
            widget,
            content,
            app,
            device_count: Cell::new(0),
        })
    }

    pub fn device_count(&self) -> usize {
        self.device_count.get()
    }

    /// Rebuild the page from the sidebar's latest merged device list.
    pub fn refresh(self: &Rc<Self>) {
        let Some(app) = self.app.upgrade() else { return };
        let devices = app.sidebar.device_list();
        let connections = app.sidebar.connections();
        let lan = app.sidebar.lan_state();
        self.device_count.set(devices.len());

        while let Some(child) = self.content.first_child() {
            self.content.remove(&child);
        }

        self.content.append(&self.hero(&devices));
        if let Some(folders) = self.folders_section() {
            self.content.append(&folders);
        }

        let mut groups: BTreeMap<u8, (&'static str, Vec<&Device>)> = BTreeMap::new();
        for dev in &devices {
            let order = dev.class.section_order();
            let key = dev.class.section_key();
            groups.entry(order).or_insert((key, Vec::new())).1.push(dev);
        }
        if groups.is_empty() {
            self.content.append(&self.empty_devices());
        } else {
            for (_, (key, list)) in groups {
                let flow = overview_flow(3);
                for dev in list {
                    flow.insert(&self.device_card(dev), -1);
                }
                self.content.append(&section(i18n::tr(key), &flow));
            }
        }

        self.content
            .append(&self.network_section(&devices, &connections, &lan));
        if let LanState::Ready(services) = &lan {
            if !services.is_empty() {
                self.content.append(&self.lan_section(services));
            }
        }
    }

    fn lan_section(&self, services: &[network::LanService]) -> gtk::Widget {
        let flow = overview_flow(3);
        for svc in services {
            let detail = format!("{} · {}", svc.protocol_label(), svc.host_label());
            let card = overview_action_card(
                svc.icon_name(),
                &svc.name,
                &detail,
                &svc.tooltip(),
            );
            {
                let weak = self.app.clone();
                let conn = svc.connection();
                card.connect_clicked(move |_| {
                    if let Some(app) = weak.upgrade() {
                        network::activate_connection(&app, &conn);
                    }
                });
            }
            flow.insert(&card, -1);
        }
        section(i18n::tr("discovered_services"), &flow)
    }

    fn network_section(
        &self,
        devices: &[Device],
        connections: &[NetworkConnection],
        lan: &LanState,
    ) -> gtk::Widget {
        let flow = overview_flow(3);
        let local = overview_action_card(
            "network-workgroup-symbolic",
            i18n::tr("local_network"),
            &lan.status_text(),
            i18n::tr("local_network_subtitle"),
        );
        {
            let weak = self.app.clone();
            local.connect_clicked(move |_| {
                if let Some(app) = weak.upgrade() {
                    app.navigate_active(Location::Network);
                }
            });
        }
        flow.insert(&local, -1);

        let connect = overview_action_card(
            "network-server-symbolic",
            i18n::tr("connect_server"),
            i18n::tr("proto_summary"),
            i18n::tr("proto_summary"),
        );
        {
            let weak = self.app.clone();
            connect.connect_clicked(move |_| {
                if let Some(app) = weak.upgrade() {
                    network::show_connect_dialog(&app, None);
                }
            });
        }
        flow.insert(&connect, -1);

        for conn in connections {
            let connected = network::connected_path(conn, devices).is_some();
            let status = i18n::tr(if connected {
                "connected_short"
            } else {
                "not_connected_short"
            });
            let icon = if conn.scheme == "smb" {
                "folder-remote-symbolic"
            } else {
                "network-server-symbolic"
            };
            let detail = format!("{} · {}", conn.protocol_label(), status);
            let mut tooltip = conn.tooltip();
            tooltip.push_str("\n");
            tooltip.push_str(&detail);
            let card = overview_action_card(icon, &conn.display_label(), &detail, &tooltip);
            {
                let weak = self.app.clone();
                let conn = conn.clone();
                card.connect_clicked(move |_| {
                    if let Some(app) = weak.upgrade() {
                        network::activate_connection(&app, &conn);
                    }
                });
            }
            {
                let weak = self.app.clone();
                let conn = conn.clone();
                let widget = card.clone();
                let gesture = gtk::GestureClick::new();
                gesture.set_button(gdk::BUTTON_SECONDARY);
                gesture.connect_pressed(move |_, _, x, y| {
                    network::show_connection_menu(&widget, &conn, &weak, x, y);
                });
                card.add_controller(gesture);
            }
            flow.insert(&card, -1);
        }
        section(i18n::tr("network_locations"), &flow)
    }

    fn hero(&self, devices: &[Device]) -> gtk::Widget {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        row.add_css_class("parvaz-overview-hero");
        row.set_valign(gtk::Align::Center);

        let icon = gtk::Image::from_icon_name("computer-symbolic");
        icon.set_pixel_size(52);
        icon.set_valign(gtk::Align::Center);
        icon.add_css_class("parvaz-overview-hero-icon");

        let text = gtk::Box::new(gtk::Orientation::Vertical, 3);
        text.set_hexpand(true);
        text.set_valign(gtk::Align::Center);

        let title = gtk::Label::new(Some(&glib::host_name().to_string()));
        title.set_xalign(0.0);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.add_css_class("parvaz-overview-title");

        let subtitle = gtk::Label::new(Some(&format!(
            "{} · {}",
            i18n::tr("pc_subtitle"),
            i18n::devices_count(devices.len())
        )));
        subtitle.set_xalign(0.0);
        subtitle.set_ellipsize(gtk::pango::EllipsizeMode::End);
        subtitle.add_css_class("parvaz-overview-subtitle");

        text.append(&title);
        text.append(&subtitle);
        row.append(&icon);
        row.append(&text);
        row.upcast()
    }

    fn folders_section(&self) -> Option<gtk::Widget> {
        let special = |dir: glib::UserDirectory| glib::user_special_dir(dir);
        let mut folders: Vec<(&'static str, &'static str, PathBuf)> = Vec::new();
        let home = glib::home_dir();
        if home.is_dir() {
            folders.push(("home", "user-home-symbolic", home));
        }
        for (key, icon, dir) in [
            ("desktop", "user-desktop-symbolic", glib::UserDirectory::Desktop),
            ("documents", "folder-documents-symbolic", glib::UserDirectory::Documents),
            ("downloads", "folder-download-symbolic", glib::UserDirectory::Downloads),
            ("pictures", "folder-pictures-symbolic", glib::UserDirectory::Pictures),
            ("music", "folder-music-symbolic", glib::UserDirectory::Music),
            ("videos", "folder-videos-symbolic", glib::UserDirectory::Videos),
        ] {
            if let Some(path) = special(dir) {
                if path.is_dir() {
                    folders.push((key, icon, path));
                }
            }
        }
        if folders.is_empty() {
            return None;
        }
        let flow = overview_flow(4);
        for (key, icon, path) in folders {
            let btn = gtk::Button::new();
            btn.add_css_class("parvaz-overview-folder");
            btn.set_size_request(190, -1);
            btn.set_hexpand(true);
            btn.set_tooltip_text(Some(&path.to_string_lossy()));

            let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            row.set_valign(gtk::Align::Center);
            let img = gtk::Image::from_icon_name(icon);
            img.set_pixel_size(26);
            img.set_valign(gtk::Align::Center);
            img.add_css_class("parvaz-overview-folder-icon");
            let label = gtk::Label::new(Some(i18n::tr(key)));
            label.set_xalign(0.0);
            label.set_hexpand(true);
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            label.add_css_class("parvaz-overview-folder-label");
            row.append(&img);
            row.append(&label);
            btn.set_child(Some(&row));

            let weak = self.app.clone();
            btn.connect_clicked(move |_| {
                if let Some(app) = weak.upgrade() {
                    app.navigate_active(Location::Local(path.clone()));
                }
            });
            flow.insert(&btn, -1);
        }
        Some(section(i18n::tr("folders"), &flow))
    }

    fn device_card(&self, dev: &Device) -> gtk::Button {
        let card = gtk::Button::new();
        card.add_css_class("parvaz-overview-card");
        if dev.is_mounted() {
            card.add_css_class("parvaz-device-mounted");
        } else {
            card.add_css_class("parvaz-device-unmounted");
        }
        card.set_size_request(250, -1);
        card.set_hexpand(true);
        card.set_valign(gtk::Align::Start);
        card.set_tooltip_text(Some(&dev.tooltip));

        let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        row.set_valign(gtk::Align::Center);
        let icon = gtk::Image::from_gicon(&dev.icon);
        icon.set_pixel_size(36);
        icon.set_valign(gtk::Align::Center);
        icon.add_css_class("parvaz-overview-card-icon");
        row.append(&icon);

        let text = gtk::Box::new(gtk::Orientation::Vertical, 4);
        text.set_hexpand(true);
        text.set_valign(gtk::Align::Center);

        let title = gtk::Label::new(Some(&dev.label));
        title.set_xalign(0.0);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.add_css_class("parvaz-overview-card-title");
        text.append(&title);

        let mounted = dev.is_mounted();
        let mut detail_parts: Vec<String> = Vec::new();
        if !dev.detail.is_empty() {
            detail_parts.push(dev.detail.clone());
        }
        if !mounted {
            detail_parts.push(i18n::tr("not_mounted_short").to_string());
        }
        let detail_text = detail_parts.join(" · ");
        if !detail_text.is_empty() {
            let detail = gtk::Label::new(Some(&detail_text));
            detail.set_xalign(0.0);
            detail.set_ellipsize(gtk::pango::EllipsizeMode::End);
            detail.add_css_class("parvaz-overview-card-detail");
            text.append(&detail);
        }

        if let Some(usage) = dev.usage() {
            let bar = gtk::ProgressBar::new();
            bar.set_fraction(usage.used_fraction());
            bar.set_halign(gtk::Align::Fill);
            bar.add_css_class("parvaz-usage-bar");
            bar.add_css_class("parvaz-overview-usage-bar");
            text.append(&bar);

            let caption_text = i18n::space_summary(
                &model::format_size(usage.available),
                &model::format_size(usage.total),
            );
            let caption = gtk::Label::new(Some(&caption_text));
            caption.set_xalign(0.0);
            caption.set_ellipsize(gtk::pango::EllipsizeMode::End);
            caption.add_css_class("parvaz-overview-card-caption");
            text.append(&caption);

            let mut tip = dev.tooltip.clone();
            tip.push_str(&format!(
                "\n{} · {}",
                caption_text,
                i18n::used_percent(usage.used_percent())
            ));
            card.set_tooltip_text(Some(&tip));
        } else if let Some(size) = dev.unmounted_size() {
            let caption = gtk::Label::new(Some(&model::format_size(size)));
            caption.set_xalign(0.0);
            caption.set_ellipsize(gtk::pango::EllipsizeMode::End);
            caption.add_css_class("parvaz-overview-card-caption");
            text.append(&caption);
        }

        row.append(&text);
        card.set_child(Some(&row));

        {
            let weak = self.app.clone();
            let dev = dev.clone();
            card.connect_clicked(move |_| {
                if let Some(app) = weak.upgrade() {
                    devices::activate_device(&app, &dev);
                }
            });
        }
        {
            let weak = self.app.clone();
            let dev = dev.clone();
            let widget = card.clone();
            let gesture = gtk::GestureClick::new();
            gesture.set_button(gdk::BUTTON_SECONDARY);
            gesture.connect_pressed(move |_, _, x, y| {
                devices::show_device_menu(&widget, &dev, &weak, x, y);
            });
            card.add_controller(gesture);
        }
        card
    }

    fn empty_devices(&self) -> gtk::Widget {
        let container = gtk::Box::new(gtk::Orientation::Vertical, 8);
        container.add_css_class("parvaz-overview-empty");
        container.set_halign(gtk::Align::Fill);

        let icon = gtk::Image::from_icon_name("drive-harddisk-symbolic");
        icon.set_pixel_size(38);
        icon.set_halign(gtk::Align::Center);
        icon.add_css_class("parvaz-overview-empty-icon");

        let title = gtk::Label::new(Some(i18n::tr("no_devices")));
        title.set_halign(gtk::Align::Center);
        title.add_css_class("parvaz-overview-empty-title");

        let body = gtk::Label::new(Some(i18n::tr("no_devices_body")));
        body.set_wrap(true);
        body.set_justify(gtk::Justification::Center);
        body.set_halign(gtk::Align::Center);
        body.add_css_class("parvaz-overview-card-detail");

        container.append(&icon);
        container.append(&title);
        container.append(&body);
        container.upcast()
    }
}

pub(crate) fn overview_action_card(icon_name: &str, title_text: &str, detail_text: &str, tooltip: &str) -> gtk::Button {
    let card = gtk::Button::new();
    card.add_css_class("parvaz-overview-card");
    card.set_size_request(250, -1);
    card.set_hexpand(true);
    card.set_valign(gtk::Align::Start);
    card.set_tooltip_text(Some(tooltip));

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    row.set_valign(gtk::Align::Center);
    let icon = gtk::Image::from_icon_name(icon_name);
    icon.set_pixel_size(30);
    icon.set_valign(gtk::Align::Center);
    icon.add_css_class("parvaz-overview-card-icon");
    row.append(&icon);

    let text = gtk::Box::new(gtk::Orientation::Vertical, 4);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    let title = gtk::Label::new(Some(title_text));
    title.set_xalign(0.0);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    title.add_css_class("parvaz-overview-card-title");
    text.append(&title);
    if !detail_text.is_empty() {
        let detail = gtk::Label::new(Some(detail_text));
        detail.set_xalign(0.0);
        detail.set_ellipsize(gtk::pango::EllipsizeMode::End);
        detail.add_css_class("parvaz-overview-card-detail");
        text.append(&detail);
    }
    row.append(&text);
    card.set_child(Some(&row));
    card
}

pub(crate) fn overview_flow(max_per_line: u32) -> gtk::FlowBox {
    let flow = gtk::FlowBox::new();
    flow.set_selection_mode(gtk::SelectionMode::None);
    flow.set_homogeneous(true);
    flow.set_min_children_per_line(1);
    flow.set_max_children_per_line(max_per_line);
    flow.set_row_spacing(12);
    flow.set_column_spacing(12);
    flow.set_valign(gtk::Align::Start);
    flow.set_halign(gtk::Align::Fill);
    flow.set_hexpand(true);
    flow.add_css_class("parvaz-overview-flow");
    flow
}

pub(crate) fn section(title_text: &str, body: &impl IsA<gtk::Widget>) -> gtk::Widget {
    let container = gtk::Box::new(gtk::Orientation::Vertical, 10);
    container.add_css_class("parvaz-overview-section");
    let title = gtk::Label::new(Some(title_text));
    title.set_xalign(0.0);
    title.add_css_class("parvaz-overview-section-title");
    container.append(&title);
    container.append(body);
    container.upcast()
}
