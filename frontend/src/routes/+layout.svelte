<script lang="ts">
  import { page } from "$app/state";
  import "../app.css";
  import type { LayoutProps } from "./$types";

  let { data, children }: LayoutProps = $props();

  const navItems = [
    { href: "/", label: "Overview" },
    { href: "/projects", label: "Projects" },
    { href: "/schedule", label: "Schedule" },
    { href: "/runs", label: "Runs" },
    { href: "/admin", label: "Admin" },
  ] as const;

  function isActive(href: string, pathname: string): boolean {
    if (href === "/") {
      return pathname === "/";
    }
    return pathname === href || pathname.startsWith(`${href}/`);
  }
</script>

<div class="min-h-screen bg-zinc-950 text-zinc-100">
  <header class="border-b border-zinc-800 bg-zinc-900/60 backdrop-blur">
    <div class="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-4 px-6 py-4">
      <div class="flex items-center gap-3">
        <a href="/" class="font-mono text-lg font-semibold tracking-tight text-amber-400">
          garimpo
        </a>
        <span class="rounded border border-zinc-800 px-2 py-0.5 font-mono text-xs text-zinc-400">
          control plane
        </span>
      </div>

      {#if data.admin?.status === "authenticated"}
        <div class="flex flex-wrap items-center gap-6">
          <nav class="flex flex-wrap items-center gap-5 text-sm" aria-label="Main navigation">
            {#each navItems as item (item.href)}
              {@const active = isActive(item.href, page.url.pathname)}
              <a
                href={item.href}
                aria-current={active ? "page" : undefined}
                class={active
                  ? "font-medium text-amber-300"
                  : "text-zinc-400 transition-colors hover:text-zinc-100"}
              >
                {item.label}
              </a>
            {/each}
          </nav>

          <form method="POST" action="/logout">
            <button
              type="submit"
              class="rounded border border-zinc-700 bg-zinc-900 px-3 py-1.5 text-xs font-medium
                     text-zinc-300 transition-colors hover:border-zinc-600 hover:bg-zinc-800
                     hover:text-zinc-100"
            >
              Sign out
            </button>
          </form>
        </div>
      {:else if data.admin?.status === "must_change_password"}
        <div class="flex items-center gap-4">
          <span
            class="rounded border border-amber-500/40 bg-amber-500/10 px-2.5 py-1 font-mono
                   text-xs text-amber-300"
          >
            Password change required
          </span>
          <form method="POST" action="/logout">
            <button
              type="submit"
              class="rounded border border-zinc-700 bg-zinc-900 px-3 py-1.5 text-xs font-medium
                     text-zinc-300 transition-colors hover:border-zinc-600 hover:bg-zinc-800
                     hover:text-zinc-100"
            >
              Sign out
            </button>
          </form>
        </div>
      {/if}
    </div>
  </header>

  <main class="mx-auto max-w-6xl px-6 py-8">
    {@render children()}
  </main>
</div>
