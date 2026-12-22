<script lang="ts">
    import { invoke } from "@tauri-apps/api/core";
    import { onMount } from "svelte";
    import { slide } from "svelte/transition";
    import { Eraser, Plus, Send, Activity } from "lucide-svelte";
    import BetterInputField from "@src/generalComponents/BetterInputField.svelte";
    import { hapticManager, hapticSettings } from "@src/lib/stores";
    import { Route } from "@src/lib/json/jsonTypes";
    import {
        appStatus,
        clearOscMonitor,
        lastHapticSent,
        oscMonitor
    } from "@src/lib/HapticManager";

    type DeviceProbe = { url: string; status: number; body: string };

    onMount(async () => {
        await hapticManager.start();
    });

    // --- simulate an OSC message -------------------------------------------
    let testAddress = "/avatar/parameters/pat_left";
    let testValue = 0.5;
    let oscError: string | null = null;

    async function sendOsc() {
        oscError = null;
        try {
            await invoke("sendTestOsc", { address: testAddress, value: testValue });
        } catch (err) {
            oscError = String(err);
        }
    }

    // --- device checks ------------------------------------------------------
    let strengths: Record<string, number> = {};
    let probes: Record<string, string> = {};
    let manualDest = "";

    function strengthOf(dest: string): number {
        return strengths[dest] ?? 50;
    }

    async function sendStrength(dest: string, strength: number) {
        if (!dest) {
            return;
        }
        probes[dest] = "sending...";
        try {
            await invoke("sendToHapticInstance", { dest, strength: Math.floor(strength) });
            probes[dest] = `sent ${Math.floor(strength)}`;
        } catch (err) {
            probes[dest] = String(err);
        }
    }

    async function ping(dest: string) {
        if (!dest) {
            return;
        }
        probes[dest] = "checking...";
        try {
            const probe = await invoke<DeviceProbe>("pingHapticInstance", { dest });
            probes[dest] = `${probe.status} ${probe.body.slice(0, 120)}`;
        } catch (err) {
            probes[dest] = String(err);
        }
    }

    // --- incoming OSC -------------------------------------------------------
    async function addRouteFor(address: string) {
        hapticSettings.Routes = [...hapticSettings.routes, new Route(address, "")];
        await hapticSettings.save();
    }

    function time(at: number): string {
        return new Date(at).toLocaleTimeString();
    }

    // Route destinations only cover channels something is routed to. Ask each
    // device's /status for its full channel list so unrouted motors can be
    // tested too.
    let discovered: string[] = [];

    async function discoverChannels(dests: string[]) {
        const origins = new Set<string>();
        for (const dest of dests) {
            try {
                origins.add(new URL(dest).origin);
            } catch {
                // not a URL; nothing to discover
            }
        }

        const found: string[] = [];
        for (const origin of origins) {
            try {
                const probe = await invoke<DeviceProbe>("pingHapticInstance", { dest: origin });
                const channels = JSON.parse(probe.body)?.channels;
                if (Array.isArray(channels)) {
                    for (const channel of channels) {
                        if (typeof channel?.name === "string") found.push(`${origin}/${channel.name}`);
                    }
                }
            } catch {
                // offline, or firmware without /status: fall back to the routes
            }
        }
        discovered = found;
    }

    $: routeDests = Array.from(
        new Set($hapticSettings.Routes.map((route) => route.dest).filter((dest): dest is string => !!dest))
    );
    $: discoverChannels(routeDests);
    $: destinations = Array.from(new Set([...routeDests, ...discovered])).sort();
    $: routed = new Set($hapticSettings.Routes.map((route) => route.src));
</script>

<div class="h-full bg-grid-100 w-full overflow-y-auto">
    <div class="p-4 flex flex-col gap-3">
        <!-- what we are testing against -->
        <div class="bg-base-200 rounded-lg px-2 py-2 text-sm">
            {#if $appStatus?.osc}
                <div>
                    <span class="text-success">●</span>
                    {$appStatus.mode === "remote" ? "Daemon" : "This window"} is listening on UDP
                    {$appStatus.osc.port}
                </div>
                <div class="opacity-50">
                    Messages sent from here go through the real engine: matching, mapping and the
                    device request.
                </div>
            {:else}
                <div class="text-warning">No OSC listener is running.</div>
            {/if}
        </div>

        <!-- simulate a VRChat parameter -->
        <div class="bg-base-200 rounded-lg px-2 py-2">
            <div class="font-bold text-sm pb-1">Send a parameter</div>
            <BetterInputField placeholder="OSC address" bind:value={testAddress} />
            <div class="flex items-center gap-2">
                <input
                    type="range"
                    class="range range-info range-xs grow"
                    min="0"
                    max="1"
                    step="0.01"
                    bind:value={testValue}
                    on:change={sendOsc} />
                <span class="font-mono text-sm w-10 text-right">{testValue.toFixed(2)}</span>
            </div>
            <div class="flex gap-2 pt-2">
                <button class="btn btn-sm btn-info grow" on:click={sendOsc}>
                    <Send class="w-4 h-4" /> Send
                </button>
                <button class="btn btn-sm" on:click={() => { testValue = 0; sendOsc(); }}>
                    Zero
                </button>
            </div>
            {#if oscError}
                <div class="text-error text-sm pt-1" transition:slide>{oscError}</div>
            {/if}
            {#if $lastHapticSent}
                <div class="text-sm pt-1 font-mono truncate" transition:slide>
                    engine → {$lastHapticSent.dest} : {$lastHapticSent.strength}
                    <span class="opacity-50">({time($lastHapticSent.at)})</span>
                </div>
            {:else}
                <div class="text-sm pt-1 opacity-50">
                    Nothing sent to a device yet. An address with no route is ignored.
                </div>
            {/if}
        </div>

        <!-- everything arriving on the OSC port -->
        <div class="bg-base-200 rounded-lg px-2 py-2">
            <div class="flex items-center">
                <div class="font-bold text-sm">
                    <Activity class="w-4 h-4 inline" /> Incoming ({$oscMonitor.length})
                </div>
                <button class="btn btn-ghost btn-xs ml-auto" on:click={clearOscMonitor}>
                    <Eraser class="w-4 h-4" />
                </button>
            </div>
            {#if $oscMonitor.length === 0}
                <div class="text-sm opacity-50 py-1">
                    Nothing yet. Turn OSC on in VRChat, or use the sender above.
                </div>
            {:else}
                <div class="flex flex-col max-h-64 overflow-y-auto">
                    {#each $oscMonitor as entry (entry.address)}
                        <div class="flex items-center gap-1 text-sm border-b border-base-300 py-1">
                            <span class="w-3 shrink-0 {routed.has(entry.address) ? 'text-success' : 'opacity-30'}">
                                {routed.has(entry.address) ? "●" : "○"}
                            </span>
                            <button
                                class="font-mono truncate grow text-left hover:underline"
                                title={entry.address}
                                on:click={() => (testAddress = entry.address)}>
                                {entry.address}
                            </button>
                            <span class="font-mono opacity-70 shrink-0">
                                {entry.numeric !== null ? entry.numeric.toFixed(2) : entry.value}
                            </span>
                            {#if !routed.has(entry.address)}
                                <button
                                    class="btn btn-ghost btn-xs shrink-0"
                                    title="Add a route for this address"
                                    on:click={() => addRouteFor(entry.address)}>
                                    <Plus class="w-3 h-3" />
                                </button>
                            {/if}
                        </div>
                    {/each}
                </div>
                <div class="text-sm opacity-50 pt-1">
                    ● has a route, ○ does not. Click an address to load it above.
                </div>
            {/if}
        </div>

        <!-- talk to the devices directly, skipping OSC entirely -->
        <div class="bg-base-200 rounded-lg px-2 py-2">
            <div class="font-bold text-sm pb-1">Devices</div>
            {#each destinations as dest}
                <div class="border-b border-base-300 py-1">
                    <div class="font-mono text-sm truncate" title={dest}>{dest}</div>
                    <div class="flex items-center gap-2">
                        <input
                            type="range"
                            class="range range-info range-xs grow"
                            min="0"
                            max="100"
                            step="1"
                            value={strengthOf(dest)}
                            on:input={(e) => (strengths[dest] = Number(e.currentTarget.value))}
                            on:change={() => sendStrength(dest, strengthOf(dest))} />
                        <span class="font-mono text-sm w-8 text-right">{strengthOf(dest)}</span>
                    </div>
                    <div class="flex gap-2">
                        <button class="btn btn-xs grow" on:click={() => sendStrength(dest, strengthOf(dest))}>
                            Send
                        </button>
                        <button class="btn btn-xs grow" on:click={() => sendStrength(dest, 0)}>
                            Off
                        </button>
                        <button class="btn btn-xs grow" on:click={() => ping(dest)}>Status</button>
                    </div>
                    {#if probes[dest]}
                        <div class="text-sm font-mono opacity-70 break-all" transition:slide>
                            {probes[dest]}
                        </div>
                    {/if}
                </div>
            {/each}

            {#if destinations.length === 0}
                <div class="text-sm opacity-50">No routes with a destination yet.</div>
            {/if}

            <div class="pt-2">
                <BetterInputField placeholder="Any device URL" bind:value={manualDest} />
                <div class="flex gap-2">
                    <button class="btn btn-xs grow" on:click={() => sendStrength(manualDest, strengthOf(manualDest))}>
                        Send {strengthOf(manualDest)}
                    </button>
                    <button class="btn btn-xs grow" on:click={() => sendStrength(manualDest, 0)}>Off</button>
                    <button class="btn btn-xs grow" on:click={() => ping(manualDest)}>Status</button>
                </div>
                {#if manualDest && probes[manualDest]}
                    <div class="text-sm font-mono opacity-70 break-all" transition:slide>
                        {probes[manualDest]}
                    </div>
                {/if}
            </div>
        </div>
    </div>
</div>
