// SPDX-License-Identifier: GPL-3.0-or-later
//! Dedicated local-network page: discovered Avahi/DNS-SD services, saved
//! servers and quick actions for scanning or connecting to a server.

use crate::app::AppState;
use crate::i18n;
use crate::network::{self, LanState, NetworkConnection};
use crate::overview::{overview_action_card, overview_flow, section};
use gtk::gdk;
use gtk::prelude::*;
use libadwaita as adw;
use std::rc::{Rc, Weak};

pub struct NetworkPage {
    pub widget: gtk::ScrolledWindow,
    content: gtk::Box,
    app: Weak<AppState>,
}

impl NetworkPage {
    pub fn new(app: Weak<AppState>) -> Rc<Self> {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 20);
        content.add_css_class("parvaz-overview");
        content.add_css_class("parvaz-network-page");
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
        widget.add_css_class("parvaz-network-scroll");
        widget.set_child(Some(&clamp));

        Rc::new(Self {
            widget,
            content,
            app,
        })
    }

    /// Rebuild the page from the sidebar's cached scan state and connections.
    pub fn refresh(self: &Rc<Self>) {
        let Some(app) = self.app.upgrade() else { return };
        let state = app.sidebar.lan_state();
        let connections = app.sidebar.connections();
        let devices = app.sidebar.device_list();

        while let Some(child) = self.content.first_child() {
            self.content.remove(&child);
        }

        self.content.append(&self.hero(&state));
        self.content
            .append(&self.discovered_section(&state));
        self.content
            .append(&self.saved_section(&connections, &devices));
    }

    fn hero(&self, state: &LanState) -> gtk::Widget {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        row.add_css_class("parvaz-overview-hero");
        row.set_valign(gtk::Align::Center);

        let icon = gtk::Image::from_icon_name("network-workgroup-symbolic");
        icon.set_pixel_size(46);
        icon.set_valign(gtk::Align::Center);
        icon.add_css_class("parvaz-overview-hero-icon");

        let text = gtk::Box::new(gtk::Orientation::Vertical, 3);
        text.set_hexpand(true);
        text.set_valign(gtk::Align::Center);

        let title = gtk::Label::new(Some(i18n::tr("local_network")));
        title.set_xalign(0.0);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.add_css_class("parvaz-overview-title");

        let subtitle = gtk::Label::new(Some(&format!(
            "{} · {}",
            i18n::tr("local_network_subtitle"),
            state.status_text()
        )));
        subtitle.set_xalign(0.0);
        subtitle.set_ellipsize(gtk::pango::EllipsizeMode::End);
        subtitle.add_css_class("parvaz-overview-subtitle");

        text.append(&title);
        text.append(&subtitle);
        row.append(&icon);
        row.append(&text);

        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        actions.set_valign(gtk::Align::Center);
        actions.add_css_class("parvaz-network-actions");

        let refresh = gtk::Button::new();
        refresh.set_icon_name("view-refresh-symbolic");
        refresh.set_tooltip_text(Some(i18n::tr("refresh")));
        refresh.add_css_class("flat");
        refresh.set_sensitive(!state.is_scanning());
        {
            let weak = self.app.clone();
            refresh.connect_clicked(move |_| {
                if let Some(app) = weak.upgrade() {
                    app.sidebar.refresh_lan();
                }
            });
        }
        actions.append(&refresh);

        let connect = gtk::Button::with_label(i18n::tr("connect_server"));
        connect.add_css_class("suggested-action");
        {
            let weak = self.app.clone();
            connect.connect_clicked(move |_| {
                if let Some(app) = weak.upgrade() {
                    network::show_connect_dialog(&app, None);
                }
            });
        }
        actions.append(&connect);
        row.append(&actions);
        row.upcast()
    }

    fn discovered_section(&self, state: &LanState) -> gtk::Widget {
        let body: gtk::Widget = match state {
            LanState::Scanning => status_box(
                "network-workgroup-symbolic",
                i18n::tr("scanning_network_title"),
                i18n::tr("scanning_network_body"),
                Some("parvaz-network-spinner"),
                false,
            ),
            LanState::Ready(list) if list.is_empty() => status_box(
                "network-offline-symbolic",
                i18n::tr("no_lan_services_title"),
                i18n::tr("no_lan_services_body"),
                None,
                false,
            ),
            LanState::Ready(list) => {
                let flow = overview_flow(3);
                for svc in list {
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
                flow.upcast()
            }
            LanState::Unavailable => status_box(
                "network-offline-symbolic",
                i18n::tr("lan_unavailable_title"),
                i18n::tr("lan_unavailable_body"),
                None,
                false,
            ),
            LanState::Failed(msg) => status_box(
                "dialog-error-symbolic",
                i18n::tr("lan_scan_failed_title"),
                msg,
                None,
                true,
            ),
        };
        section(i18n::tr("discovered_services"), &body)
    }

    fn saved_section(
        &self,
        connections: &[NetworkConnection],
        devices: &[crate::devices::Device],
    ) -> gtk::Widget {
        if connections.is_empty() {
            let empty = gtk::Box::new(gtk::Orientation::Vertical, 6);
            empty.add_css_class("parvaz-network-hint");
            let label = gtk::Label::new(Some(i18n::tr("no_saved_connections")));
            label.set_wrap(true);
            label.set_xalign(0.0);
            label.add_css_class("parvaz-overview-card-detail");
            empty.append(&label);
            return section(i18n::tr("saved_connections"), &empty);
        }
        let flow = overview_flow(3);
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
            tooltip.push('\n');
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
        section(i18n::tr("saved_connections"), &flow)
    }
}

fn status_box(
    icon_name: &str,
    title_text: &str,
    body_text: &str,
    extra_icon_class: Option<&str>,
    error: bool,
) -> gtk::Widget {
    let container = gtk::Box::new(gtk::Orientation::Vertical, 8);
    container.add_css_class("parvaz-overview-empty");
    container.add_css_class("parvaz-network-status");
    container.set_halign(gtk::Align::Fill);

    if let Some(class) = extra_icon_class {
        let spinner = gtk::Spinner::new();
        spinner.set_size_request(32, 32);
        spinner.set_halign(gtk::Align::Center);
        spinner.add_css_class(class);
        spinner.start();
        container.append(&spinner);
    } else {
        let icon = gtk::Image::from_icon_name(icon_name);
        icon.set_pixel_size(38);
        icon.set_halign(gtk::Align::Center);
        icon.add_css_class("parvaz-overview-empty-icon");
        if error {
            icon.add_css_class("parvaz-network-status-error");
        }
        container.append(&icon);
    }

    let title = gtk::Label::new(Some(title_text));
    title.set_halign(gtk::Align::Center);
    title.set_wrap(true);
    title.set_justify(gtk::Justification::Center);
    title.add_css_class("parvaz-overview-empty-title");
    container.append(&title);

    if !body_text.is_empty() {
        let body = gtk::Label::new(Some(body_text));
        body.set_wrap(true);
        body.set_justify(gtk::Justification::Center);
        body.set_halign(gtk::Align::Center);
        body.add_css_class("parvaz-overview-card-detail");
        container.append(&body);
    }
    container.upcast()
}
