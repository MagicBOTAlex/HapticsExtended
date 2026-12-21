import {invoke} from '@tauri-apps/api/core';
import { Route } from './json/jsonTypes';
import { writable, type Subscriber, type Unsubscriber } from 'svelte/store';

/** Set when a saved change only takes effect after a restart (ports). */
export const restartRequired = writable(false);

// Loaded from whichever instance owns the engine: this process, or a daemon.
export class Settings {
  public routes: Route[];
  public port: number;
  /**
   * When true we let the OS pick a free UDP port and announce it to VRChat over
   * OSCQuery (mDNS + a small HTTP server), instead of squatting on `port`.
   * That is what lets Haptics Extended run alongside other OSC apps, which
   * would otherwise fight over port 9001.
   */
  public useOscQuery: boolean;
  /** Port of the local control API that other instances attach to. */
  public controlPort: number;
  private store = writable<Settings>(this);

  constructor(
    routes: Route[] | undefined = undefined,
    port: number | undefined = undefined,
    useOscQuery: boolean | undefined = undefined,
    controlPort: number | undefined = undefined
  ) {
    this.routes = routes ?? [];
    this.port = port ?? 9001;
    this.useOscQuery = useOscQuery ?? true;
    this.controlPort = controlPort ?? 9430;
  }

  subscribe(run: Subscriber<Settings>): Unsubscriber {
    return this.store.subscribe(run);
  }

  get Routes() {
    return this.routes;
  }

  set Routes(rs: Route[]) {
    this.routes = rs;
    this.store.set(this);
  }

  /**
   * Reads the settings from the running engine (which loaded them from disk).
   * @returns a Settings instance, or null if anything went wrong.
   */
  static async tryLoadSettings(): Promise<Settings | null> {
    let obj: any;
    try {
      obj = await invoke<any>("loadSettings");
    } catch (err) {
      console.error("Could not read the settings", err);
      return null;
    }

    try {
      const routes = (obj.routes ?? []).map((r: any) => Route.fromObject(r));
      return new Settings(routes, obj.port, obj.useOscQuery, obj.controlPort);
    } catch (err) {
      console.error("One of the routes failed to parse", err);
      return null;
    }
  }

  /** The plain object the Rust side expects; never the class instance. */
  private payload() {
    return {
      routes: this.routes.map((route) => ({
        src: route.src ?? "",
        dest: route.dest ?? "",
        mapping: {
          from: { upper: route.mapping.from.upper, lower: route.mapping.from.lower },
          to: { upper: route.mapping.to.upper, lower: route.mapping.to.lower }
        }
      })),
      port: this.port,
      useOscQuery: this.useOscQuery,
      controlPort: this.controlPort
    };
  }

  /**
   * Saves through the engine, so a change made in the GUI also reaches a
   * running daemon instead of only touching the file on disk.
   */
  public async save(): Promise<boolean> {
    try {
      const result = await invoke<{ restartRequired: boolean }>('saveSettings', {
        settings: this.payload()
      });
      restartRequired.set(result.restartRequired);
      this.store.set(this);
      return true;
    } catch (err) {
      console.error('Could not save the settings', err);
      return false;
    }
  }

  public addRoute(){
    this.routes.push(new Route());
    this.store.set(this);
  }

  public removeRoute(route: Route): boolean {
    const idx = this.routes.findIndex(r => r.src === route.src);

    if (idx == -1) {
      return false;
    }

    this.routes.splice(idx, 1);
    this.store.set(this);
    return true;
  }
}
