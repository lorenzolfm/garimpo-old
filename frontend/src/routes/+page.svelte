<script lang="ts">
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();
</script>

<section class="space-y-6">
  <div class="flex flex-wrap items-center justify-between gap-4">
    <div>
      <h1 class="text-2xl font-semibold tracking-tight">Fuzzing &amp; Mutation Control Plane</h1>
      <p class="mt-1 text-sm text-zinc-400">
        Schedule booked fuzzing and mutation-testing slots and inspect run outputs.
      </p>
    </div>

    <div
      class="flex items-center gap-2 rounded-full border border-zinc-800 bg-zinc-900 px-3.5 py-1.5
             font-mono text-xs"
    >
      {#if data.backend.ok}
        <span class="h-2 w-2 rounded-full bg-emerald-400"></span>
        <span class="text-emerald-300">gRPC: {data.backend.message}</span>
      {:else}
        <span class="h-2 w-2 rounded-full bg-rose-400"></span>
        <span class="text-rose-300" title={data.backend.detail}>gRPC unreachable</span>
      {/if}
    </div>
  </div>

  <div class="grid gap-4 md:grid-cols-3">
    <div class="rounded-lg border border-zinc-800 bg-zinc-900/50 p-5">
      <h2 class="font-mono text-xs uppercase tracking-wider text-zinc-400">Schedule</h2>
      <p class="mt-2 text-sm text-zinc-300">No slots booked yet.</p>
    </div>
    <div class="rounded-lg border border-zinc-800 bg-zinc-900/50 p-5">
      <h2 class="font-mono text-xs uppercase tracking-wider text-zinc-400">Active Runs</h2>
      <p class="mt-2 text-sm text-zinc-300">Idle.</p>
    </div>
    <div class="rounded-lg border border-zinc-800 bg-zinc-900/50 p-5">
      <h2 class="font-mono text-xs uppercase tracking-wider text-zinc-400">Projects</h2>
      <p class="mt-2 text-sm text-zinc-300">No projects registered yet.</p>
    </div>
  </div>
</section>
