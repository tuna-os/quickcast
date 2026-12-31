import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import {bubblePosition, restoreFrame, savedPosition} from './geometry.js';

export default class QuickcastDesktop extends Extension {
    enable() {
        this._settings = this.getSettings();
        this._windows = new Map();
        this._timers = new Set();
        this._created = global.display.connect('window-created', (_display, window) => {
            let attempts = 0;
            const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 100, () => {
                if (this._track(window) || ++attempts >= 20) {
                    this._timers.delete(id);
                    return GLib.SOURCE_REMOVE;
                }
                return GLib.SOURCE_CONTINUE;
            });
            this._timers.add(id);
        });
        for (const actor of global.get_window_actors())
            this._track(actor.meta_window);
        this._button = new PanelMenu.Button(0.0, 'Quickcast');
        this._button.add_child(new St.Icon({icon_name: 'camera-video-symbolic', style_class: 'system-status-icon'}));
        this._button.menu.addAction('Start / stop recording', () => this._activate('toggle-record', []));
        Main.panel.addToStatusArea(this.uuid, this._button);
    }

    _activate(action, parameters) {
        Gio.DBus.session.call('org.tunaos.Quickcast', '/org/tunaos/Quickcast',
            'org.gtk.Actions', 'Activate',
            new GLib.Variant('(sava{sv})', [action, parameters, {}]),
            null, Gio.DBusCallFlags.NONE, 2000, null, (connection, result) => {
                try { connection.call_finish(result); }
                catch (error) { console.debug(`Quickcast: ${error.message}`); }
            });
    }

    _track(window) {
        if (window.get_gtk_application_id() !== 'org.tunaos.Quickcast' ||
            window.get_title() !== 'Quickcast Webcam')
            return false;
        if (this._windows.has(window))
            return true;
        window.make_above();
        window.stick();
        const frame = restoreFrame({
            x: this._settings.get_double('x'),
            y: this._settings.get_double('y'),
            width: this._settings.get_int('width'),
        }, this._workArea(window));
        window.move_resize_frame(false, frame.x, frame.y, frame.width, frame.height);
        const changed = () => this._update(window);
        const signals = [window.connect('position-changed', changed), window.connect('size-changed', changed)];
        signals.push(window.connect('unmanaged', () => {
            this._windows.delete(window);
        }));
        this._windows.set(window, signals);
        this._update(window);
        return true;
    }

    _workArea(window) {
        return global.workspace_manager.get_active_workspace().get_work_area_for_monitor(window.get_monitor());
    }

    _update(window) {
        const frame = window.get_frame_rect();
        const monitor = Main.layoutManager.monitors[window.get_monitor()];
        if (!monitor || frame.width <= 0 || frame.height <= 0)
            return;
        const {x, y} = savedPosition(frame, this._workArea(window));
        this._settings.set_double('x', x);
        this._settings.set_double('y', y);
        this._settings.set_int('width', frame.width);
        this._settings.set_int('height', frame.height);
        const bubble = bubblePosition(frame, monitor);
        this._activate('bubble-position', [new GLib.Variant('(ddd)', [bubble.x, bubble.y, bubble.width])]);
    }

    disable() {
        global.display.disconnect(this._created);
        for (const timer of this._timers)
            GLib.Source.remove(timer);
        this._timers.clear();
        for (const [window, signals] of this._windows) {
            for (const signal of signals)
                window.disconnect(signal);
            window.unmake_above();
            window.unstick();
        }
        this._windows.clear();
        this._button.destroy();
        this._settings = null;
    }
}
