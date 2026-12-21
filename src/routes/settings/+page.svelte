<script lang="ts">
    import InstanceRoute from "./SettingsComp/InstanceRoute.svelte";
    import { Plus, Save } from "lucide-svelte";
    import { hapticManager, hapticSettings } from "@src/lib/stores";
    import { restartRequired } from "@src/lib/Settings";
    import {
        appError,
        appStatus,
        lastHapticSent,
        lastOscMessage
    } from "@src/lib/HapticManager";
    import { onMount } from "svelte";
    import { fly, slide } from "svelte/transition";
    import BetterInputField from "@src/generalComponents/BetterInputField.svelte";

    onMount(async ()=>{
        await hapticManager.start();
    });

    let settingsHasChanged = false;
    function onSettingsChanged(){
        settingsHasChanged = true;
        console.log("Setting changed detected");
    }
</script>

<div class="h-full bg-grid-100 w-full overflow-y-auto relative">
    <div class="px-4 pt-4 flex flex-col gap-2">
        <!-- where the engine is actually running -->
        <div class="bg-base-200 px-2 py-2 rounded-lg text-sm">
            {#if $appError}
                <div class="text-error">Could not reach the engine: {$appError}</div>
            {:else if $appStatus}
                {#if $appStatus.mode === "remote"}
                    {#if $appStatus.connected}
                        <div>
                            <span class="text-success">●</span>
                            Attached to a running
                            {$appStatus.daemon?.headless ? "daemon" : "instance"}
                            (pid {$appStatus.daemon?.pid}) on control port {$appStatus.controlPort}
                        </div>
                        <div class="opacity-50">
                            Changes here are applied to it, not to a second copy.
                        </div>
                    {:else}
                        <div class="text-warning">
                            <span>●</span> Lost contact with the daemon on port {$appStatus.controlPort}, retrying...
                        </div>
                    {/if}
                {:else}
                    <div>
                        <span class="text-success">●</span> Running the engine in this window
                        {#if $appStatus.controlPort}
                            (control port {$appStatus.controlPort})
                        {/if}
                    </div>
                {/if}

                {#if $appStatus.osc}
                    <div class="opacity-70">
                        {#if $appStatus.osc.oscQuery}
                            OSC on UDP {$appStatus.osc.port}, announced over OSCQuery (HTTP {$appStatus.osc.httpPort})
                        {:else}
                            OSC on UDP {$appStatus.osc.port}
                        {/if}
                    </div>
                {/if}
                {#if $appStatus.osc?.oscQueryError}
                    <div class="text-warning">
                        OSCQuery could not start ({$appStatus.osc.oscQueryError}), fell back to the fixed port.
                    </div>
                {/if}
                {#if $appStatus.warning}
                    <div class="text-warning">{$appStatus.warning}</div>
                {/if}
            {:else}
                <div class="opacity-50">Connecting...</div>
            {/if}
        </div>

        <!-- live activity -->
        {#if $lastOscMessage || $lastHapticSent}
            <div class="bg-base-200 px-2 py-1 rounded-lg text-sm" transition:slide>
                {#if $lastOscMessage}
                    <div class="font-mono truncate opacity-70">
                        {$lastOscMessage.address} {$lastOscMessage.value}
                    </div>
                {/if}
                {#if $lastHapticSent}
                    <div class="font-mono truncate">
                        → {$lastHapticSent.dest} : {$lastHapticSent.strength}
                    </div>
                {/if}
            </div>
        {/if}

        <div class="bg-base-200 px-2 py-2 rounded-lg">
            <label class="flex items-center gap-3 cursor-pointer">
                <input
                    type="checkbox"
                    class="toggle toggle-info"
                    bind:checked={hapticSettings.useOscQuery}
                    on:change={() => { onSettingsChanged(); }} />
                <span>Use OSCQuery (recommended for VRChat)</span>
            </label>
            <div class="opacity-50 text-sm pb-1">
                Announces this app to VRChat over mDNS on a free port, so it can run
                alongside other OSC apps instead of fighting over port 9001.
            </div>

            {#if !hapticSettings.useOscQuery}
                <div transition:slide>
                    <BetterInputField min="0" max="65535" type="number" bind:value={hapticSettings.port} on:input={()=>{
                        onSettingsChanged();
                    }} placeholder="OSC receive port"/>
                </div>
            {/if}

            <BetterInputField min="0" max="65535" type="number" bind:value={hapticSettings.controlPort} on:input={()=>{
                onSettingsChanged();
            }} placeholder="Control port (daemon)"/>
            <div class="opacity-50 text-sm">
                Note: port changes only take effect after a restart
            </div>

            {#if $restartRequired}
                <div class="text-warning text-sm" transition:slide>
                    Saved. Restart the app (or the daemon) for the new ports to take effect.
                </div>
            {/if}
        </div>
    </div>

    <div class="grid grid-cols-1 grid-flow-row p-4 gap-4 w-full">
        {#each $hapticSettings.Routes as balls, i}
            <InstanceRoute onChanged={onSettingsChanged} bind:route={hapticSettings.routes[i]} />
        {/each}
    </div>
    <div class="fixed flex z-10 bottom-0 left-0 m-2 rounded-lg backdrop-blur-md bg-base-100/30">
        <button class="btn btn-info btn-square m-2" on:click={()=>{
            hapticSettings.addRoute();
        }}><Plus /></button>
        {#if settingsHasChanged}
        <div transition:fly={{ x: -50, duration: 300 }}>
            <button class="btn btn-success btn-square m-2" on:click={async () => {
                await hapticSettings.save();
                settingsHasChanged = false;
                }}>
              <Save />
            </button>
        </div>
      {/if}
    </div>
</div>
