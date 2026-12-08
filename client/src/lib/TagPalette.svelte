<script lang="ts">
  import type { EmojiGroup, V5TagGroup } from "./api";

  let {
    isV5 = false,
    v5TagGroups = [],
    emojiGroups = [],
    onInsertInline,
    onInsertScoped,
  }: {
    isV5?: boolean;
    v5TagGroups?: V5TagGroup[];
    emojiGroups?: EmojiGroup[];
    onInsertInline: (token: string) => void;
    onInsertScoped?: (open: string, close: string) => void;
  } = $props();

  let activeTab = $state(0);

  $effect(() => {
    const count = isV5 ? v5TagGroups.length : emojiGroups.length;
    if (activeTab >= count) {
      activeTab = 0;
    }
  });
</script>

<details class="palette">
  <summary>
    {isV5 ? "タグを挿入（ささやき・笑い・演技）" : "絵文字を挿入（v4）"}
  </summary>

  {#if isV5}
    {#if v5TagGroups.length > 0}
      <div class="palette-tabs" role="tablist" aria-label="タグカテゴリ">
        {#each v5TagGroups as group, idx}
          <button
            type="button"
            role="tab"
            class:active={activeTab === idx}
            aria-selected={activeTab === idx}
            onclick={() => (activeTab = idx)}
          >
            {group.title}
          </button>
        {/each}
      </div>
      <div class="palette-chips">
        {#each v5TagGroups[activeTab]?.items ?? [] as item}
          <button
            type="button"
            class="chip"
            title={`${item.tag} — ${item.description}`}
            onclick={() => {
              if (item.scoped && item.open && item.close && onInsertScoped) {
                onInsertScoped(item.open, item.close);
              } else {
                onInsertInline(item.tag);
              }
            }}
          >
            <span class="chip-label">{item.label}</span>
            <code class="chip-code">{item.scoped ? item.open : item.tag}</code>
          </button>
        {/each}
      </div>
    {/if}
  {:else if emojiGroups.length > 0}
    <div class="palette-tabs" role="tablist" aria-label="絵文字カテゴリ">
      {#each emojiGroups as group, idx}
        <button
          type="button"
          role="tab"
          class:active={activeTab === idx}
          aria-selected={activeTab === idx}
          onclick={() => (activeTab = idx)}
        >
          {group.title}
        </button>
      {/each}
    </div>
    <div class="palette-chips">
      {#each emojiGroups[activeTab]?.items ?? [] as item}
        <button
          type="button"
          class="chip"
          title={`${item.label} — ${item.description}`}
          onclick={() => onInsertInline(item.emoji)}
        >
          <span>{item.emoji}</span>
          <span class="chip-label">{item.label}</span>
        </button>
      {/each}
    </div>
  {/if}
</details>

<style lang="sass">
  .palette
    border: 1px solid var(--c-border-subtle)
    border-radius: var(--radius-sm)
    padding: var(--sp-2) var(--sp-3)
    background: var(--c-wash-base)
    summary
      cursor: pointer
      font-size: var(--fs-xs)
      color: var(--c-muted)
      user-select: none
      &:focus-visible
        outline: 2px solid var(--c-accent)
        outline-offset: 2px
  .palette-tabs
    display: flex
    flex-wrap: wrap
    gap: var(--sp-1)
    margin-top: var(--sp-2)
    button
      padding: var(--sp-1) var(--sp-2)
      border: 1px solid var(--c-border)
      border-radius: var(--radius-sm)
      background: var(--c-surface)
      color: var(--c-muted)
      font-size: var(--fs-xs)
      cursor: pointer
      &.active
        border-color: var(--c-accent)
        background: var(--c-accent-subtle)
        color: var(--c-on-surface)
  .palette-chips
    display: flex
    flex-wrap: wrap
    gap: var(--sp-1)
    margin-top: var(--sp-2)
  .chip
    display: inline-flex
    align-items: center
    gap: var(--sp-1)
    padding: var(--sp-1) var(--sp-2)
    border: 1px solid var(--c-border)
    border-radius: var(--radius-sm)
    background: var(--c-surface-raised)
    color: var(--c-on-surface)
    font-size: var(--fs-xs)
    cursor: pointer
    &:hover
      border-color: var(--c-accent)
      background: var(--c-hover-1)
    &:focus-visible
      outline: 2px solid var(--c-accent)
      outline-offset: 2px
  .chip-label
    font-weight: 500
  .chip-code
    color: var(--c-muted)
    font-size: var(--fs-xs)
</style>
