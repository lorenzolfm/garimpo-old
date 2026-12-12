<script lang="ts">
  import "../app.css";

  let { children } = $props();
</script>

<div class="min-h-screen bg-zinc-950 text-zinc-100">
  <header class="border-b border-zinc-800 bg-zinc-900/60 backdrop-blur">
    <div class="mx-auto flex max-w-6xl items-center justify-between px-6 py-4">
      <div class="flex items-center gap-3">
        <a href="/" class="font-mono text-lg font-semibold tracking-tight text-amber-400">
          garimpo
        </a>
        <span class="rounded border border-zinc-800 px-2 py-0.5 font-mono text-xs text-zinc-400">
          control plane
        </span>
      </div>
      <nav class="flex items-center gap-6 text-sm text-zinc-400">
        <a href="/" class="text-zinc-100">Overview</a>
      </nav>
    </div>
  </header>

  <main class="mx-auto max-w-6xl px-6 py-8">
    {@render children()}
  </main>
</div>
