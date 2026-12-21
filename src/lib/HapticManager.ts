import { invoke } from '@tauri-apps/api/core';
import { listen } from "@tauri-apps/api/event";
import { OscPayload, type RawOscPayload } from "@src/lib/types/OscPayload";
import { writable } from "svelte/store";

/** The OSC listener of whichever instance owns the engine. */
export type OscServerInfo = {
    port: number;
    oscQuery: boolean;
    httpPort: number | null;
    oscQueryError: string | null;
};

/** Status reported by an instance we are attached to. */
export type DaemonStatus = {
    app: string;
    version: string;
    pid: number;
    headless: boolean;
    osc: OscServerInfo | null;
    settingsPath: string;
    controlPort: number | null;
    routes: number;
};

export type AppStatus = {
    /** "embedded": we own the engine. "remote": a daemon does. */
    mode: "embedded" | "remote";
    connected: boolean;
    controlPort: number | null;
    daemon: DaemonStatus | null;
    osc: OscServerInfo | null;
    settingsPath: string;
    headless: boolean;
    warning: string | null;
};

export type HapticSent = { src: string; dest: string; strength: number };

/** How this process is running, and what the engine is doing. */
export const appStatus = writable<AppStatus | null>(null);
/** Set when the status could not be read at all. */
export const appError = writable<string | null>(null);
/** Most recent OSC message, for the activity readout. */
export const lastOscMessage = writable<{ address: string; value: string; at: number } | null>(null);

/** One row per OSC address seen, newest address first, for the testing screen. */
export type MonitorEntry = {
    address: string;
    value: string;
    numeric: number | null;
    at: number;
    count: number;
};
export const oscMonitor = writable<MonitorEntry[]>([]);
const MONITOR_LIMIT = 60;

export function clearOscMonitor() {
    oscMonitor.set([]);
}
/** Most recent haptic request the engine sent to a device. */
export const lastHapticSent = writable<(HapticSent & { at: number }) | null>(null);

export class HapticManager {
    public isRunning = false;
    private listening = false;

    constructor() {

    }

    /**
     * Routing happens in Rust now (so it keeps working with no window open);
     * this only mirrors what is going on for the UI.
     */
    async handleOscMessage(rawPayload: RawOscPayload) {
        const oscPayload = OscPayload.fromRaw(rawPayload);
        const value = oscPayload.args.map((arg) => String(arg)).join(", ");
        const first = oscPayload.args[0];
        const numeric = typeof first === "number" ? first : typeof first === "boolean" ? (first ? 1 : 0) : null;
        const at = Date.now();

        lastOscMessage.set({ address: oscPayload.address, value, at });

        oscMonitor.update((entries) => {
            const index = entries.findIndex((entry) => entry.address === oscPayload.address);
            if (index >= 0) {
                const entry = entries[index];
                const updated = [...entries];
                updated[index] = { ...entry, value, numeric, at, count: entry.count + 1 };
                return updated;
            }
            return [
                { address: oscPayload.address, value, numeric, at, count: 1 },
                ...entries
            ].slice(0, MONITOR_LIMIT);
        });
    }

    /** One-off manual shot at a device, used for testing a route. */
    public async sendToHapticInstance(destUrl: string, strength: number = 100): Promise<void> {
        await invoke("sendToHapticInstance", { dest: destUrl, strength: Math.floor(strength) });
    }

    /**
     * Attaches to the engine. The engine itself is started by Rust at launch,
     * either in this process or in a daemon we connected to.
     */
    public async start() {
        if (!this.listening) {
            this.listening = true;
            await listen<RawOscPayload>("OnOscMessage", async (event) => {
                await this.handleOscMessage(event.payload);
            });
            await listen<HapticSent>("OnHapticSent", (event) => {
                lastHapticSent.set({ ...event.payload, at: Date.now() });
            });
            await listen("OnSettingsChanged", async () => {
                await this.refreshStatus();
            });
            await listen<{ connected: boolean }>("OnDaemonConnection", async () => {
                await this.refreshStatus();
            });
        }

        await this.refreshStatus();
        this.isRunning = true;
    }

    public async refreshStatus(): Promise<AppStatus | null> {
        try {
            const status = await invoke<AppStatus>("getAppStatus");
            appStatus.set(status);
            appError.set(null);
            return status;
        } catch (err) {
            appError.set(String(err));
            console.error("Could not read the app status", err);
            return null;
        }
    }

    public async stop() {
        console.warn("Stopping the engine from the UI is not implemented");
    }

    public map(
        value: number,
        inMin: number,
        inMax: number,
        outMin: number,
        outMax: number
    ): number {
        const mapped = ((value - inMin) * (outMax - outMin)) / (inMax - inMin) + outMin;
        return Math.min(Math.max(mapped, Math.min(outMin, outMax)), Math.max(outMin, outMax));
    }

}
