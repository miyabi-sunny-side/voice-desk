<script lang="ts">
  import { onMount } from "svelte";
  import {
    api,
    ApiError,
    type JobRecord,
    type ReferenceAudio,
  } from "../lib/api";
  import Icon from "../lib/Icon.svelte";
  import TagPalette from "../lib/TagPalette.svelte";
  import { insertScopedTag, insertText } from "../lib/create";
  import {
    info,
    labelsState,
    loadHold,
    loadInfo,
    loadLabels,
    loadVoices,
    playback,
    voicesState,
  } from "../lib/state.svelte";
  import {
    buildFamilyTabs,
    buildJobPayload,
    createInitialDrafts,
    jobMatchesFamily,
    MODEL_FAMILY_LABELS,
    parseFamilyQuery,
    pickInitialFamily,
    reconcileFamilyModels,
    reconcileVoiceSelection,
    toggleModelSelection,
    validateFamilyDraft,
    voiceFamilyOf,
    type FamilyDraft,
    type IrodoriMode,
    type ModelFamilyId,
  } from "../lib/workbench";

  let formOpen = $state(true);
  let jobs = $state<JobRecord[]>([]);
  let references = $state<ReferenceAudio[]>([]);
  let loading = $state(true);
  let error = $state("");
  let submitting = $state(false);

  const initialRequestedFamily =
    typeof window !== "undefined"
      ? parseFamilyQuery(window.location.search)
      : null;

  let activeFamily = $state<ModelFamilyId>(
    initialRequestedFamily ?? "irodori-v5",
  );
  let familyUserChosen = $state(initialRequestedFamily !== null);
  let familyQueryPresent = $state(initialRequestedFamily !== null);
  let drafts = $state<Record<ModelFamilyId, FamilyDraft>>(
    createInitialDrafts(),
  );
  let textEl = $state<HTMLTextAreaElement | null>(null);
  let tabButtons = $state<(HTMLButtonElement | null)[]>([]);

  // Single-slot audio player
  let playingTakeId = $state<string | null>(null);
  let audioEl = $state<HTMLAudioElement | null>(null);

  let engines = $derived(info.value?.engines ?? []);
  let mioPresets = $derived(
    engines.find((e) => e.id === "mio-tts")?.presets ?? [],
  );
  let familyTabs = $derived(
    buildFamilyTabs(info.value, jobs, voicesState.items),
  );
  let currentTab = $derived(
    familyTabs.find((t) => t.id === activeFamily) ?? familyTabs[0],
  );
  let draft = $derived(drafts[activeFamily]);
  let familyVoices = $derived(
    voicesState.items.filter((v) => voiceFamilyOf(v) === activeFamily),
  );
  let selectedVoice = $derived(
    familyVoices.find((v) => String(v.id) === draft.voiceId) ?? null,
  );
  let familyJobs = $derived(
    jobs.filter((j) => jobMatchesFamily(j, activeFamily, voicesState.items)),
  );
  let availableModelKeys = $derived(
    new Set(
      (currentTab?.models ?? []).filter((m) => m.available).map((m) => m.key),
    ),
  );
  let validation = $derived(
    validateFamilyDraft(activeFamily, draft, currentTab, selectedVoice),
  );

  // Pick a valid initial family once engine info (and initial jobs if a query was given) load.
  $effect(() => {
    if (familyTabs.length === 0) return;
    const exists = familyTabs.some((t) => t.id === activeFamily);
    if (!exists) {
      if (loading && initialRequestedFamily === activeFamily) {
        return;
      }
      const next = pickInitialFamily(familyTabs, null);
      if (next !== activeFamily) {
        activeFamily = next;
        if (familyQueryPresent) {
          syncFamilyUrl(next);
        }
      }
      familyUserChosen = true;
    } else if (!familyUserChosen) {
      const next = pickInitialFamily(familyTabs, null);
      if (next !== activeFamily) {
        activeFamily = next;
      }
      familyUserChosen = true;
    }
  });

  // Reconcile per-family model selections without re-checking after user clears all.
  $effect(() => {
    for (const tab of familyTabs) {
      const current = drafts[tab.id];
      const next = reconcileFamilyModels(current, tab.models);
      const changed =
        next.modelsInitialized !== current.modelsInitialized ||
        next.selectedModels.length !== current.selectedModels.length ||
        next.selectedModels.some((k, i) => k !== current.selectedModels[i]);
      if (changed) {
        current.selectedModels = next.selectedModels;
        current.modelsInitialized = next.modelsInitialized;
      }
    }
  });

  // Keep selected voice valid when voice list updates.
  $effect(() => {
    const valid = reconcileVoiceSelection(draft.voiceId, familyVoices);
    if (valid !== draft.voiceId) {
      draft.voiceId = valid;
    }
  });

  // Ensure MioTTS default preset tracks available server presets.
  $effect(() => {
    if (
      mioPresets.length > 0 &&
      !mioPresets.includes(drafts["mio-tts"].presetId)
    ) {
      drafts["mio-tts"].presetId = mioPresets[0];
    }
  });

  $effect(() => {
    const activeLabel = labelsState.activeId;
    void refreshJobs(activeLabel);
  });

  onMount(() => {
    void loadInfo();
    void loadVoices();
    void loadReferences();
    const timer = window.setInterval(() => {
      if (
        jobs.some((j) =>
          j.takes.some((t) => t.status === "queued" || t.status === "running"),
        )
      ) {
        void refreshJobs(labelsState.activeId, true);
        void loadHold();
      }
    }, 1500);
    return () => {
      window.clearInterval(timer);
      stopAudio();
    };
  });

  function syncFamilyUrl(family: ModelFamilyId) {
    if (typeof window === "undefined") return;
    const url = new URL(window.location.href);
    url.searchParams.set("family", family);
    window.history.replaceState(
      null,
      "",
      `${url.pathname}${url.search}${url.hash}`,
    );
  }

  function selectFamily(family: ModelFamilyId) {
    activeFamily = family;
    familyUserChosen = true;
    familyQueryPresent = true;
    error = "";
    syncFamilyUrl(family);
  }

  function onFamilyTabKeydown(event: KeyboardEvent, index: number) {
    if (familyTabs.length === 0) return;
    let nextIndex = -1;
    if (event.key === "ArrowRight") {
      nextIndex = (index + 1) % familyTabs.length;
    } else if (event.key === "ArrowLeft") {
      nextIndex = (index - 1 + familyTabs.length) % familyTabs.length;
    } else if (event.key === "Home") {
      nextIndex = 0;
    } else if (event.key === "End") {
      nextIndex = familyTabs.length - 1;
    } else {
      return;
    }
    event.preventDefault();
    selectFamily(familyTabs[nextIndex].id);
    tabButtons[nextIndex]?.focus();
  }

  function familyJobCount(family: ModelFamilyId): number {
    return jobs.filter((j) => jobMatchesFamily(j, family, voicesState.items))
      .length;
  }

  function onToggleModel(key: string, event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const next = toggleModelSelection(
      draft.selectedModels,
      key,
      input.checked,
      availableModelKeys,
    );
    draft.selectedModels = next;
    draft.modelsInitialized = true;
    // Guarantee DOM checked property always matches reactive state.
    input.checked = next.includes(key);
  }

  async function loadReferences() {
    try {
      const res = await api.references();
      references = res.references ?? [];
    } catch {
      // Optional asset list.
    }
  }

  async function refreshJobs(labelId: string, silent = false) {
    if (!silent) loading = true;
    try {
      const res = await api.jobs(labelId);
      jobs = res.jobs ?? [];
    } catch (err) {
      if (!silent) {
        error =
          err instanceof ApiError
            ? err.message
            : "ジョブ一覧を読み込めませんでした。";
      }
    } finally {
      if (!silent) loading = false;
    }
  }

  async function onUploadRef(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    const targetFamily = activeFamily;
    try {
      const uploaded = await api.uploadReference(file);
      references = [uploaded, ...references];
      drafts[targetFamily].referenceId = String(uploaded.id);
    } catch (err) {
      error =
        err instanceof ApiError
          ? err.message
          : "参照音声をアップロードできませんでした。";
    } finally {
      input.value = "";
    }
  }

  function applyInlineToken(token: string) {
    const res = insertText(
      draft.text,
      textEl?.selectionStart ?? null,
      textEl?.selectionEnd ?? null,
      token,
    );
    draft.text = res.text;
    requestAnimationFrame(() => {
      if (textEl) {
        textEl.focus();
        textEl.setSelectionRange(res.caret, res.caret);
      }
    });
  }

  function applyScopedTag(open: string, close: string) {
    const res = insertScopedTag(
      draft.text,
      textEl?.selectionStart ?? null,
      textEl?.selectionEnd ?? null,
      open,
      close,
    );
    draft.text = res.text;
    requestAnimationFrame(() => {
      if (textEl) {
        textEl.focus();
        textEl.setSelectionRange(res.caret, res.caret);
      }
    });
  }

  async function submitJob(event: Event) {
    event.preventDefault();
    if (!validation.canSubmit) {
      if (validation.reason) error = validation.reason;
      return;
    }
    error = "";
    submitting = true;
    try {
      const payload = buildJobPayload({
        family: activeFamily,
        labelId: labelsState.activeId,
        draft,
        selectedVoice,
      });
      await api.createJob(payload);
      await Promise.all([
        refreshJobs(labelsState.activeId),
        loadLabels(),
        loadHold(),
      ]);
    } catch (err) {
      error =
        err instanceof ApiError
          ? err.message
          : "ジョブを投入できませんでした。";
    } finally {
      submitting = false;
    }
  }

  function playOrStop(takeId: string, url: string) {
    if (playingTakeId === takeId) {
      stopAudio();
      return;
    }
    stopAudio();
    const el = new Audio(url);
    el.volume = playback.volume;
    el.onended = () => {
      if (playingTakeId === takeId) playingTakeId = null;
    };
    audioEl = el;
    playingTakeId = takeId;
    void el.play();
  }

  function stopAudio() {
    if (audioEl) {
      audioEl.pause();
      audioEl = null;
    }
    playingTakeId = null;
  }

  async function addMoreTakes(jobId: string, extraCount: number) {
    try {
      await api.addTakes(jobId, { count: extraCount });
      await refreshJobs(labelsState.activeId, true);
      await loadHold();
    } catch (err) {
      error =
        err instanceof ApiError
          ? err.message
          : "テイクを追加できませんでした。";
    }
  }

  async function toggleAdopt(job: JobRecord, takeId: string) {
    const next = job.adopted_take_id === takeId ? null : takeId;
    try {
      await api.adoptTake(job.id, next);
      await refreshJobs(labelsState.activeId, true);
    } catch (err) {
      error =
        err instanceof ApiError ? err.message : "採用を更新できませんでした。";
    }
  }

  async function settle(jobId: string) {
    try {
      await api.settleJob(jobId);
      await refreshJobs(labelsState.activeId, true);
    } catch (err) {
      error =
        err instanceof ApiError
          ? err.message
          : "本採用を完了できませんでした。";
    }
  }

  async function toggleFav(takeId: string, current: boolean) {
    await api.setTakeFavorite(takeId, !current);
    await refreshJobs(labelsState.activeId, true);
  }

  async function cancelOrRetake(takeId: string, status: string) {
    if (status === "queued" || status === "running") {
      await api.cancelTake(takeId);
    } else {
      await api.retake(takeId);
    }
    await refreshJobs(labelsState.activeId, true);
    await loadHold();
  }

  async function removeTake(takeId: string) {
    await api.deleteTake(takeId);
    await refreshJobs(labelsState.activeId, true);
  }

  async function removeJob(jobId: string) {
    await api.deleteJob(jobId);
    await Promise.all([refreshJobs(labelsState.activeId, true), loadLabels()]);
  }

  function statusLabel(status: string): string {
    switch (status) {
      case "queued":
        return "待機中";
      case "running":
        return "生成中";
      case "done":
        return "完了";
      case "failed":
        return "失敗";
      case "canceled":
        return "中止";
      default:
        return status;
    }
  }

  let familyLabel = $derived(
    currentTab?.label ?? MODEL_FAMILY_LABELS[activeFamily],
  );
</script>

<div class="workbench-shell">
  {#if familyTabs.length > 0}
    <div class="family-bar" role="tablist" aria-label="モデル系統">
      {#each familyTabs as tab, idx (tab.id)}
        {@const countInFamily = familyJobCount(tab.id)}
        <button
          bind:this={tabButtons[idx]}
          type="button"
          role="tab"
          id={`family-tab-${tab.id}`}
          aria-controls={`family-panel-${tab.id}`}
          aria-selected={activeFamily === tab.id}
          tabindex={activeFamily === tab.id ? 0 : -1}
          class="family-tab"
          class:active={activeFamily === tab.id}
          class:unavailable={!tab.available}
          onclick={() => selectFamily(tab.id)}
          onkeydown={(e) => onFamilyTabKeydown(e, idx)}
        >
          <span>{tab.label}</span>
          {#if countInFamily > 0}
            <span class="tab-count tabular">{countInFamily}</span>
          {/if}
          {#if !tab.available}
            <span class="tab-state">停止中</span>
          {/if}
        </button>
      {/each}
    </div>
  {/if}

  <div
    class="workbench"
    class:collapsed={!formOpen}
    role={familyTabs.length > 0 ? "tabpanel" : undefined}
    id={familyTabs.length > 0 ? `family-panel-${activeFamily}` : undefined}
    aria-labelledby={familyTabs.length > 0
      ? `family-tab-${activeFamily}`
      : undefined}
  >
    {#if formOpen}
      <section
        class="form-pane card"
        aria-label={`${familyLabel} 生成フォーム`}
      >
        <div class="pane-head">
          <h2>{familyLabel} 生成設定</h2>
          <button
            type="button"
            class="icon-btn"
            title="フォームを折りたたむ"
            aria-label="フォームを折りたたむ"
            onclick={() => (formOpen = false)}
          >
            <Icon name="panel" size={16} />
          </button>
        </div>

        {#if info.error}
          <p class="alert" role="alert">{info.error}</p>
        {:else if currentTab && !currentTab.available}
          <p class="alert" role="alert">
            {currentTab.label} は現在利用できません。設定画面またはサーバー状態を確認してください。
          </p>
        {/if}

        <form class="gen-form" onsubmit={submitJob}>
          <label class="field">
            <span>読み上げる文章</span>
            <textarea
              bind:this={textEl}
              rows="3"
              bind:value={draft.text}
              required
              placeholder={activeFamily === "irodori-v5"
                ? "例: [soft breathy giggle]こんにちは。<whisper>ここだけの話だよ。</whisper>"
                : "セリフを入力..."}></textarea>
          </label>

          {#if activeFamily === "irodori-v5"}
            <TagPalette
              isV5={true}
              v5TagGroups={info.value?.v5_tag_groups ?? []}
              onInsertInline={applyInlineToken}
              onInsertScoped={applyScopedTag}
            />
          {:else if activeFamily === "irodori-v4"}
            <TagPalette
              isV5={false}
              emojiGroups={info.value?.emoji_groups ?? []}
              onInsertInline={applyInlineToken}
            />
          {/if}

          <label class="field">
            <span>話者（任意）</span>
            <select
              value={draft.voiceId}
              onchange={(e) =>
                (draft.voiceId = (e.currentTarget as HTMLSelectElement).value)}
            >
              <option value="">話者を使わずモデル直接指定</option>
              {#each familyVoices as v (v.id)}
                <option value={String(v.id)}>{v.name}</option>
              {/each}
            </select>
          </label>

          {#if selectedVoice}
            <div class="voice-bound" role="status">
              <span class="voice-bound-label">選択中の話者モデル</span>
              <span class="voice-bound-value">
                {selectedVoice.model || "既定モデル"}
              </span>
              {#if activeFamily === "mio-tts" && selectedVoice.preset_id}
                <span class="pill">preset: {selectedVoice.preset_id}</span>
              {/if}
            </div>
          {:else if currentTab}
            <fieldset class="model-picker">
              <legend>
                モデル（<span class="tabular"
                  >{draft.selectedModels.length}/{currentTab.models
                    .length}</span
                > 選択中）
              </legend>
              {#if currentTab.models.length === 0}
                <p class="muted field-hint">
                  利用可能なモデルが見つかりません。
                </p>
              {:else}
                <div class="model-list">
                  {#each currentTab.models as m (m.key)}
                    <label class="model-opt" class:unavailable={!m.available}>
                      <input
                        type="checkbox"
                        checked={draft.selectedModels.includes(m.key)}
                        disabled={!m.available}
                        onchange={(e) => onToggleModel(m.key, e)}
                      />
                      <span class="model-name">{m.label}</span>
                    </label>
                  {/each}
                </div>
              {/if}
            </fieldset>
            {#if currentTab.available && draft.selectedModels.length === 0}
              <p class="field-hint warn-hint" role="status">
                モデルを 1 つ以上選択してください。
              </p>
            {/if}
          {/if}

          {#if activeFamily === "irodori-v5"}
            {#if !selectedVoice}
              <label class="field">
                <span>生成方式</span>
                <select
                  value={draft.mode}
                  onchange={(e) =>
                    (draft.mode = (e.currentTarget as HTMLSelectElement)
                      .value as IrodoriMode)}
                >
                  <option value="design"
                    >言葉で声を作る（ボイスデザイン）</option
                  >
                  <option value="clone">お手本の声に似せる（クローン）</option>
                  <option value="both">お手本の声＋演技を指定</option>
                  <option value="auto">文章だけでおまかせ</option>
                </select>
              </label>

              {#if draft.mode === "design"}
                <label class="field">
                  <span>声質（誰が話すか・Voice）</span>
                  <input
                    type="text"
                    bind:value={draft.voiceCaption}
                    placeholder="例: 温かみのある低めの大人の男性の声"
                  />
                </label>
              {/if}

              {#if draft.mode === "clone" || draft.mode === "both"}
                <div class="field">
                  <span>参照音声（必須・ゼロショット複製）</span>
                  <div class="ref-row">
                    <select
                      value={draft.referenceId}
                      onchange={(e) =>
                        (draft.referenceId = (
                          e.currentTarget as HTMLSelectElement
                        ).value)}
                      aria-label="参照音声の選択"
                    >
                      <option value="">選択してください</option>
                      {#each references as r (r.id)}
                        <option value={String(r.id)}>{r.name}</option>
                      {/each}
                    </select>
                    <label class="upload-btn">
                      追加
                      <input
                        type="file"
                        accept="audio/*"
                        onchange={onUploadRef}
                        hidden
                      />
                    </label>
                  </div>
                </div>
              {/if}
            {/if}

            {#if selectedVoice || draft.mode === "design" || draft.mode === "both"}
              <label class="field">
                <span
                  >{selectedVoice
                    ? "演技（どう話すか・Style・任意）"
                    : "演技（どう話すか・Style）"}</span
                >
                <input
                  type="text"
                  bind:value={draft.styleCaption}
                  placeholder={selectedVoice
                    ? "空欄なら話者の既定。例: 緊張感のある抑えた話し方"
                    : "例: 明るく元気な話し方。テンポはやや速め"}
                />
              </label>
            {/if}
          {:else if activeFamily === "irodori-v4"}
            {#if !selectedVoice}
              <label class="field">
                <span>生成方式</span>
                <select
                  value={draft.mode}
                  onchange={(e) =>
                    (draft.mode = (e.currentTarget as HTMLSelectElement)
                      .value as IrodoriMode)}
                >
                  <option value="design"
                    >言葉で声を作る（ボイスデザイン）</option
                  >
                  <option value="clone">お手本の声に似せる（クローン）</option>
                  <option value="both">お手本の声＋話し方を指定</option>
                  <option value="auto">文章だけでおまかせ</option>
                </select>
              </label>

              {#if draft.mode === "design" || draft.mode === "both"}
                <label class="field">
                  <span>話し方（キャプション）</span>
                  <input
                    type="text"
                    bind:value={draft.caption}
                    placeholder="例: 明るく落ち着いた若い女性の声"
                  />
                </label>
              {/if}

              {#if draft.mode === "clone" || draft.mode === "both"}
                <div class="field">
                  <span>参照音声（必須・ゼロショット複製）</span>
                  <div class="ref-row">
                    <select
                      value={draft.referenceId}
                      onchange={(e) =>
                        (draft.referenceId = (
                          e.currentTarget as HTMLSelectElement
                        ).value)}
                      aria-label="参照音声の選択"
                    >
                      <option value="">選択してください</option>
                      {#each references as r (r.id)}
                        <option value={String(r.id)}>{r.name}</option>
                      {/each}
                    </select>
                    <label class="upload-btn">
                      追加
                      <input
                        type="file"
                        accept="audio/*"
                        onchange={onUploadRef}
                        hidden
                      />
                    </label>
                  </div>
                </div>
              {/if}
            {/if}
          {:else if activeFamily === "mio-tts"}
            {#if !selectedVoice}
              <div class="field">
                <span>参照音声（任意・ゼロショット複製）</span>
                <div class="ref-row">
                  <select
                    value={draft.referenceId}
                    onchange={(e) =>
                      (draft.referenceId = (
                        e.currentTarget as HTMLSelectElement
                      ).value)}
                    aria-label="参照音声の選択"
                  >
                    <option value="">なし（プリセットを使用）</option>
                    {#each references as r (r.id)}
                      <option value={String(r.id)}>{r.name}</option>
                    {/each}
                  </select>
                  <label class="upload-btn">
                    追加
                    <input
                      type="file"
                      accept="audio/*"
                      onchange={onUploadRef}
                      hidden
                    />
                  </label>
                </div>
              </div>

              {#if !draft.referenceId}
                <label class="field">
                  <span>MioTTS プリセット</span>
                  <select
                    value={draft.presetId}
                    onchange={(e) =>
                      (draft.presetId = (
                        e.currentTarget as HTMLSelectElement
                      ).value)}
                  >
                    {#each mioPresets as p (p)}
                      <option value={p} selected={draft.presetId === p}
                        >{p}</option
                      >
                    {/each}
                    {#if mioPresets.length === 0}
                      <option
                        value="jp_female"
                        selected={draft.presetId === "jp_female"}
                        >jp_female</option
                      >
                    {/if}
                  </select>
                </label>
              {/if}
            {/if}
          {/if}

          <div class="count-row">
            <span class="field-label">モデルごとのテイク数</span>
            <div class="seg">
              {#each [1, 3, 5] as n (n)}
                <button
                  type="button"
                  class:active={draft.count === n}
                  onclick={() => (draft.count = n)}
                >
                  <span class="tabular">{n}</span>
                </button>
              {/each}
            </div>
          </div>

          <details class="adv">
            <summary>
              {activeFamily === "irodori-v5"
                ? "詳細パラメータ（話速・無音・シード・CFG）"
                : activeFamily === "mio-tts"
                  ? "詳細パラメータ（話速・無音・シード・LLM）"
                  : "詳細パラメータ（話速・無音・シード）"}
            </summary>
            <div class="adv-grid">
              <label class="field">
                <span
                  >話速 (<span class="tabular">{draft.speed.toFixed(2)}</span
                  >x)</span
                >
                <input
                  type="number"
                  min="0.5"
                  max="2"
                  step="0.05"
                  bind:value={draft.speed}
                />
              </label>
              <label class="field">
                <span
                  >末尾無音 (<span class="tabular"
                    >{draft.silence.toFixed(1)}</span
                  >s)</span
                >
                <input
                  type="number"
                  min="0"
                  max="10"
                  step="0.1"
                  bind:value={draft.silence}
                />
              </label>
              <label class="field">
                <span>シード（任意）</span>
                <input type="text" bind:value={draft.seed} placeholder="自動" />
              </label>
              {#if activeFamily === "irodori-v5"}
                <label class="field">
                  <span>声質の反映度 (Voice CFG)</span>
                  <input
                    type="number"
                    min="0"
                    max="10"
                    step="0.5"
                    bind:value={draft.cfgScaleVoice}
                  />
                </label>
                <label class="field">
                  <span>演技の反映度 (Style CFG)</span>
                  <input
                    type="number"
                    min="0"
                    max="10"
                    step="0.5"
                    bind:value={draft.cfgScaleStyle}
                  />
                </label>
                <label class="field">
                  <span>タグの反映度 (Tag CFG)</span>
                  <input
                    type="number"
                    min="0"
                    max="10"
                    step="0.5"
                    bind:value={draft.cfgScaleTag}
                  />
                </label>
              {:else if activeFamily === "mio-tts"}
                <label class="field">
                  <span>Temperature</span>
                  <input
                    type="text"
                    bind:value={draft.temperature}
                    placeholder="既定 (0.8)"
                  />
                </label>
                <label class="field">
                  <span>Top-p</span>
                  <input
                    type="text"
                    bind:value={draft.topP}
                    placeholder="既定 (0.95)"
                  />
                </label>
              {/if}
              <label class="check-row">
                <input type="checkbox" bind:checked={draft.dictionaryEnabled} />
                <span>読み辞書を適用</span>
              </label>
            </div>
          </details>

          {#if validation.reason && currentTab?.available && draft.text.trim() && (selectedVoice || draft.selectedModels.length > 0)}
            <p class="field-hint warn-hint" role="status">
              {validation.reason}
            </p>
          {/if}

          {#if error}
            <p class="alert" role="alert">{error}</p>
          {/if}

          <button
            type="submit"
            class="primary submit-btn"
            disabled={submitting || !validation.canSubmit}
          >
            {submitting ? "投入中..." : "生成をキューに追加"}
          </button>
        </form>
      </section>
    {/if}

    <section class="jobs-pane" aria-label={`${familyLabel} ジョブと試聴・比較`}>
      <div class="jobs-head">
        {#if !formOpen}
          <button type="button" onclick={() => (formOpen = true)}>
            <Icon name="panel" size={16} />
            <span>生成フォーム</span>
          </button>
        {/if}
        <h2 class="pane-title">
          {familyLabel} 試聴・比較
          <span class="muted tabular">({familyJobs.length})</span>
        </h2>
        <div class="spacer"></div>
        <button
          type="button"
          class="quiet"
          onclick={() => refreshJobs(labelsState.activeId)}
        >
          <Icon name="refresh" size={15} />
          <span>更新</span>
        </button>
      </div>

      {#if loading && jobs.length === 0}
        <p class="empty muted">読み込み中...</p>
      {:else if familyJobs.length === 0}
        <div class="empty card">
          <p>{familyLabel} のジョブはまだありません。</p>
          <p class="muted">
            左のフォームでセリフを入力して生成を投入してください。
          </p>
        </div>
      {:else}
        <div class="job-list">
          {#each familyJobs as job (job.id)}
            <article class="job-card card">
              <header class="job-head">
                <div class="job-meta">
                  <p class="job-text">{job.text}</p>
                  <div class="job-tags">
                    {#if job.character}
                      <span class="pill">{job.character}</span>
                    {/if}
                    <span class="pill tabular">{job.takes.length} テイク</span>
                    {#if job.adopted_take_id}
                      <span class="pill accent">採用あり</span>
                    {/if}
                  </div>
                </div>
                <div class="job-ops">
                  <button
                    type="button"
                    class="quiet btn-xs"
                    onclick={() => addMoreTakes(job.id, 1)}
                  >
                    +1
                  </button>
                  <button
                    type="button"
                    class="quiet btn-xs"
                    onclick={() => addMoreTakes(job.id, 3)}
                  >
                    +3
                  </button>
                  {#if job.adopted_take_id && job.takes.length > 1}
                    <button
                      type="button"
                      class="btn-xs"
                      onclick={() => settle(job.id)}
                    >
                      本採用
                    </button>
                  {/if}
                  <button
                    type="button"
                    class="icon-btn"
                    title="ジョブを削除"
                    aria-label="ジョブを削除"
                    onclick={() => removeJob(job.id)}
                  >
                    <Icon name="trash" size={15} />
                  </button>
                </div>
              </header>

              <div class="take-grid">
                {#each job.takes as take, idx (take.id)}
                  <div
                    class="take-row"
                    class:adopted={job.adopted_take_id === take.id}
                  >
                    <span class="take-idx tabular">#{idx + 1}</span>
                    {#if take.status === "done" && take.audio_url}
                      <button
                        type="button"
                        class="icon-btn play-slot"
                        aria-label={playingTakeId === take.id ? "停止" : "再生"}
                        onclick={() => playOrStop(take.id, take.audio_url!)}
                      >
                        <Icon
                          name={playingTakeId === take.id ? "stop" : "play"}
                          size={16}
                        />
                      </button>
                    {:else}
                      <span
                        class="pill"
                        class:danger={take.status === "failed"}
                      >
                        {statusLabel(take.status)}
                      </span>
                    {/if}

                    <div class="take-info">
                      <span class="take-model">
                        {take.model || take.engine || "既定"}
                      </span>
                      {#if take.seed}
                        <span class="muted tabular take-seed"
                          >seed {take.seed}</span
                        >
                      {/if}
                      {#if take.error}
                        <span class="take-err">{take.error}</span>
                      {/if}
                    </div>

                    <div class="take-ops">
                      {#if take.status === "done"}
                        <button
                          type="button"
                          class="btn-xs"
                          class:accent-btn={job.adopted_take_id === take.id}
                          onclick={() => toggleAdopt(job, take.id)}
                        >
                          <Icon name="check" size={14} />
                          <span
                            >{job.adopted_take_id === take.id
                              ? "採用中"
                              : "採用"}</span
                          >
                        </button>
                        <button
                          type="button"
                          class="icon-btn"
                          class:fav-on={take.favorite}
                          aria-label="お気に入り"
                          onclick={() => toggleFav(take.id, take.favorite)}
                        >
                          <Icon name="star" size={15} />
                        </button>
                      {:else}
                        <button
                          type="button"
                          class="quiet btn-xs"
                          onclick={() => cancelOrRetake(take.id, take.status)}
                        >
                          {take.status === "queued" || take.status === "running"
                            ? "中止"
                            : "再生成"}
                        </button>
                      {/if}
                      <button
                        type="button"
                        class="icon-btn"
                        aria-label="テイクを削除"
                        onclick={() => removeTake(take.id)}
                      >
                        <Icon name="trash" size={14} />
                      </button>
                    </div>
                  </div>
                {/each}
              </div>
            </article>
          {/each}
        </div>
      {/if}
    </section>
  </div>
</div>

<style lang="sass">
  .workbench-shell
    display: flex
    flex-direction: column
    gap: var(--sp-3)

  .family-bar
    display: flex
    align-items: center
    gap: 6px
    flex-wrap: wrap
    padding-bottom: var(--sp-2)
    border-bottom: 1px solid var(--c-border-subtle)

  .family-tab
    min-height: 36px
    padding: 6px 14px
    border: 1px solid var(--c-border-subtle)
    border-radius: var(--radius-sm)
    background: var(--c-wash-base)
    color: var(--c-muted)
    font-size: var(--fs-sm)
    font-weight: 500
    white-space: nowrap

  .family-tab:hover
    background: var(--c-hover-1)
    color: var(--c-on-surface)

  .family-tab.active
    background: var(--c-accent-subtle)
    border-color: var(--c-accent)
    color: var(--c-link)
    font-weight: 600

  .family-tab.unavailable
    border-style: dashed

  .tab-count
    font-size: var(--fs-xs)
    padding: 0 6px
    border-radius: var(--radius-full)
    background: var(--c-surface)
    border: 1px solid var(--c-border-subtle)

  .tab-state
    font-size: var(--fs-xs)
    color: var(--c-danger)

  .workbench
    display: grid
    grid-template-columns: 360px minmax(0, 1fr)
    gap: var(--sp-4)
    align-items: start

  .workbench.collapsed
    grid-template-columns: minmax(0, 1fr)

  .pane-head, .jobs-head
    display: flex
    align-items: center
    gap: var(--sp-2)
    margin-bottom: var(--sp-3)

  .pane-head h2, .pane-title
    margin: 0
    font-size: var(--fs-md)
    font-weight: 600

  .pane-head h2
    flex: 1

  .spacer
    flex: 1

  .gen-form
    display: flex
    flex-direction: column
    gap: var(--sp-3)

  .field
    display: flex
    flex-direction: column
    gap: 4px
    font-size: var(--fs-sm)

  .field-label
    font-size: var(--fs-sm)

  .field-hint
    margin: 0
    font-size: var(--fs-xs)

  .warn-hint
    color: var(--c-danger)

  .voice-bound
    display: flex
    align-items: center
    flex-wrap: wrap
    gap: 6px
    padding: var(--sp-2) var(--sp-3)
    border: 1px solid var(--c-border-subtle)
    border-radius: var(--radius-sm)
    background: var(--c-wash-base)
    font-size: var(--fs-xs)

  .voice-bound-label
    color: var(--c-muted)

  .voice-bound-value
    color: var(--c-on-surface)
    font-weight: 500
    word-break: break-word

  .model-picker
    border: 1px solid var(--c-border-subtle)
    border-radius: var(--radius-sm)
    padding: var(--sp-2) var(--sp-3)
    margin: 0

  .model-picker legend
    font-size: var(--fs-xs)
    color: var(--c-muted)
    padding: 0 4px

  .model-list
    display: flex
    flex-direction: column
    gap: 4px
    max-height: 200px
    overflow-y: auto

  .model-opt
    display: flex
    align-items: center
    gap: 8px
    min-height: 28px
    padding: 2px 4px
    border-radius: var(--radius-sm)
    font-size: var(--fs-sm)
    cursor: pointer

  .model-opt:hover
    background: var(--c-hover-1)

  .model-opt.unavailable
    opacity: 0.55
    cursor: not-allowed

  .model-name
    min-width: 0
    word-break: break-word

  .ref-row
    display: flex
    gap: 6px

  .upload-btn
    border: 1px solid var(--c-border)
    border-radius: var(--radius-sm)
    padding: 6px 10px
    font-size: var(--fs-sm)
    cursor: pointer
    white-space: nowrap

  .count-row
    display: flex
    align-items: center
    justify-content: space-between

  .seg
    display: inline-flex
    border: 1px solid var(--c-border)
    border-radius: var(--radius-sm)
    overflow: hidden

  .seg button
    border: 0
    border-radius: 0
    min-height: 30px
    padding: 4px 12px

  .seg button.active
    background: var(--c-accent-subtle)
    color: var(--c-accent-ink)
    font-weight: 600

  .adv
    border-top: 1px solid var(--c-border-subtle)
    padding-top: var(--sp-2)

  .adv summary
    font-size: var(--fs-sm)
    color: var(--c-muted)
    cursor: pointer

  .adv-grid
    display: grid
    grid-template-columns: 1fr 1fr
    gap: var(--sp-2)
    margin-top: var(--sp-2)

  .check-row
    grid-column: 1 / -1
    display: flex
    align-items: center
    gap: 8px
    font-size: var(--fs-sm)

  .submit-btn
    width: 100%

  .job-list
    display: flex
    flex-direction: column
    gap: var(--sp-3)

  .job-card
    display: flex
    flex-direction: column
    gap: var(--sp-3)

  .job-head
    display: flex
    align-items: flex-start
    justify-content: space-between
    gap: var(--sp-3)

  .job-meta
    min-width: 0
    flex: 1

  .job-text
    margin: 0 0 6px
    font-weight: 500
    word-break: break-word

  .job-tags
    display: flex
    flex-wrap: wrap
    gap: 6px

  .job-ops
    display: flex
    align-items: center
    gap: 4px
    flex-shrink: 0

  .btn-xs
    min-height: 28px
    padding: 2px 8px
    font-size: var(--fs-xs)

  .take-grid
    display: flex
    flex-direction: column
    gap: 6px

  .take-row
    display: flex
    align-items: center
    gap: 8px
    padding: 6px 8px
    border: 1px solid var(--c-border-subtle)
    border-radius: var(--radius-sm)
    background: var(--c-wash-base)

  .take-row.adopted
    border-color: var(--c-accent)
    background: var(--c-accent-subtle)

  .take-idx
    font-size: var(--fs-xs)
    color: var(--c-muted)
    min-width: 24px

  .take-info
    min-width: 0
    flex: 1
    display: flex
    flex-wrap: wrap
    align-items: center
    gap: 8px

  .take-model
    font-size: var(--fs-sm)
    overflow: hidden
    text-overflow: ellipsis
    white-space: nowrap

  .take-seed
    font-size: var(--fs-xs)

  .take-err
    font-size: var(--fs-xs)
    color: var(--c-danger)

  .take-ops
    display: flex
    align-items: center
    gap: 4px
    flex-shrink: 0

  .accent-btn
    border-color: var(--c-accent)
    color: var(--c-accent-ink)

  .fav-on
    color: var(--c-accent)

  .empty
    text-align: center
    padding: var(--sp-5)

  @media (max-width: 1023px)
    .workbench
      grid-template-columns: minmax(0, 1fr)

    .take-row
      flex-wrap: wrap
</style>
