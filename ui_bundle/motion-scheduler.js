/**
 * 沙盒面板轻量桌面演出调度模板
 *
 * 职责：
 *   - 为隔离沙盒面板（`<iframe sandbox="allow-scripts">`）提供零外部依赖的权威脚本调度器。
 *   - 复用批次去重、按 `group` 并行/串行拍序推进、倍速缩放、自定义锚点测算与无障碍降级逻辑。
 *
 * 约束：
 *   - 零网络请求、零外部依赖，可直接复制到插件 `ui_bundle/` 目录并由 HTML `<script>` 加载。
 */

;(function (globalScope) {
  'use strict'

  const DEFAULT_MAX_BATCH_MS = 1200
  const DEFAULT_BASE_DURATION_MS = {
    draw: 320,
    move: 340,
    flip: 360,
    spawn: 260,
    despawn: 240,
    shuffle: 420,
    insert: 340,
    swap: 380,
    gather: 360,
    split: 300,
    orient: 280,
    badge: 320,
    eliminate: 460,
    speaker: 280,
    highlight: 420,
    roll: 560,
    count: 420,
    float: 700,
    peek: 680,
    deliver: 440,
    phase: 520,
    focus: 500,
  }

  /** 将协议 `BoardAnchor` 对象编码为标准 `data-anchor` 属性字符串。 */
  function anchorKey(anchor) {
    if (!anchor || typeof anchor !== 'object') return null
    switch (anchor.kind) {
      case 'zone': return 'zone:' + anchor.id
      case 'seat': return 'seat:' + anchor.actor_id
      case 'pile': return 'pile:' + anchor.id
      case 'instance': return 'instance:' + anchor.id
      case 'slot': return 'slot:' + anchor.id
      case 'custom': return 'custom:' + anchor.id
      default: return null
    }
  }

  /** 采集容器内全部 `[data-anchor]` 与 `[data-instance-id]` 元素的相对坐标。 */
  function measureAnchors(root) {
    const map = new Map()
    if (!root || typeof root.getBoundingClientRect !== 'function') return map
    const origin = root.getBoundingClientRect()
    const record = (key, el) => {
      const rect = el.getBoundingClientRect()
      if (rect.width === 0 && rect.height === 0) return
      const left = rect.left - origin.left
      const top = rect.top - origin.top
      map.set(key, {
        left,
        top,
        width: rect.width,
        height: rect.height,
        cx: left + rect.width / 2,
        cy: top + rect.height / 2,
      })
    }
    for (const el of root.querySelectorAll('[data-anchor]')) {
      const key = el.getAttribute('data-anchor')
      if (key) record(key, el)
    }
    for (const el of root.querySelectorAll('[data-instance-id]')) {
      const id = el.getAttribute('data-instance-id')
      if (id) record('instance:' + id, el)
    }
    return map
  }

  function prefersReducedMotion() {
    return typeof window !== 'undefined'
      && typeof window.matchMedia === 'function'
      && window.matchMedia('(prefers-reduced-motion: reduce)').matches
  }

  /**
   * 创建隔离沙盒面板内部使用的轻量演出调度器。
   *
   * @param {object} options
   * @param {HTMLElement} [options.root] 测算锚点坐标的容器（默认 `document.body`）。
   * @param {(payload: { batchId: string, mode: string, groupIndex: number, totalGroups: number, cues: Array<object>, anchors: Map<string, object> }) => void} [options.onGroup] 每拍开始时回调。
   * @param {() => void} [options.onComplete] 批次播放结束、被抢占或降级跳过时回调。
   * @param {number} [options.speed=1] 倍速系数。
   * @param {number} [options.maxBatchMs=1200] Immediate 模式单批总时长上限。
   */
  function createSandboxMotionScheduler(options) {
    const config = options || {}
    const seen = new Set()
    let speed = Number.isFinite(config.speed) && config.speed > 0 ? config.speed : 1
    const maxBatchMs = Number.isFinite(config.maxBatchMs) && config.maxBatchMs > 0
      ? config.maxBatchMs
      : DEFAULT_MAX_BATCH_MS
    let timer = null
    let advanceFn = null

    function stopTimers() {
      if (timer !== null) {
        clearTimeout(timer)
        timer = null
      }
      advanceFn = null
    }

    function finish() {
      stopTimers()
      if (typeof config.onComplete === 'function') config.onComplete()
    }

    /** `playbackSpeed` 来自宿主 `view_sync.speed`，用于缩放后续拍序时长。 */
    function schedule(presentation, playbackSpeed) {
      if (Number.isFinite(playbackSpeed) && playbackSpeed > 0) speed = playbackSpeed
      if (!presentation || !Array.isArray(presentation.cues) || presentation.cues.length === 0) {
        finish()
        return false
      }
      if (prefersReducedMotion()) {
        finish()
        return false
      }
      const batchId = String(presentation.batch_id || '')
      if (batchId && seen.has(batchId)) {
        return false
      }
      stopTimers()
      if (batchId) {
        seen.add(batchId)
        if (seen.size > 128) {
          const oldest = seen.values().next().value
          if (oldest !== undefined) seen.delete(oldest)
        }
      }

      const mode = presentation.mode === 'queue' ? 'queue' : 'immediate'
      const buckets = new Map()
      for (const cue of presentation.cues) {
        const g = Number.isFinite(cue.group) ? cue.group : 0
        if (!buckets.has(g)) buckets.set(g, [])
        buckets.get(g).push(cue)
      }
      const ordered = Array.from(buckets.entries()).sort((a, b) => a[0] - b[0])
      const rawGroups = ordered.map(([, cues]) => {
        const duration = cues.reduce((max, cue) => {
          const base = DEFAULT_BASE_DURATION_MS[cue.kind] || 320
          const hold = typeof cue.hold_ms === 'number'
            ? Math.min(Math.max(cue.hold_ms, 0), 3600)
            : (mode === 'queue' ? 900 : 0)
          return Math.max(max, base + hold)
        }, 120)
        return { cues, duration }
      })
      const rawTotal = rawGroups.reduce((sum, g) => sum + g.duration, 0)
      const compression = mode === 'immediate' && rawTotal > maxBatchMs && rawTotal > 0
        ? maxBatchMs / rawTotal
        : 1
      const groups = rawGroups.map((g) => ({
        cues: g.cues,
        durationMs: Math.max(40, Math.round((g.duration * compression) / speed)),
      }))

      const root = config.root || (typeof document !== 'undefined' ? document.body : null)
      const anchors = measureAnchors(root)

      function play(index) {
        if (index >= groups.length) {
          finish()
          return
        }
        const entry = groups[index]
        advanceFn = () => {
          stopTimers()
          play(index + 1)
        }
        if (typeof config.onGroup === 'function') {
          config.onGroup({
            batchId,
            mode,
            groupIndex: index,
            totalGroups: groups.length,
            cues: entry.cues,
            anchors,
          })
        }
        timer = setTimeout(() => {
          timer = null
          play(index + 1)
        }, entry.durationMs)
      }

      play(0)
      return true
    }

    return {
      schedule,
      preempt: finish,
      skip: finish,
      nextGroup: () => { if (advanceFn) advanceFn() },
      setSpeed: (nextSpeed) => {
        if (Number.isFinite(nextSpeed) && nextSpeed > 0) speed = nextSpeed
      },
      resetHistory: () => { seen.clear() },
      anchorKey,
      measureAnchors,
    }
  }

  const api = {
    anchorKey,
    measureAnchors,
    createSandboxMotionScheduler,
  }

  if (typeof module !== 'undefined' && module.exports) {
    module.exports = api
  }
  if (globalScope) {
    globalScope.AtpSandboxMotion = api
  }
})(typeof globalThis !== 'undefined' ? globalThis : window)
