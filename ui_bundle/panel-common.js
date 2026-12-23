/** 卡坦岛沙盒面板共用的投影通信与资源标记。每个 iframe 独立与宿主握手并核对动作回执。 */
window.CatanPanel = (() => {
  'use strict'

  const byId = id => document.getElementById(id)
  const SEAT_COLOR = ['#c04e39','#eeead6','#4887ba','#df8a37','#579a69','#9767a8']
  const RES = ['木材','砖块','羊毛','小麦','矿石']
  const elem = (tag, className, text) => {
    const element = document.createElement(tag)
    if (className) element.className = className
    if (text !== undefined) element.textContent = text
    return element
  }
  function button(text, className, run) {
    const b = elem('button', className, text)
    b.type = 'button'
    b.addEventListener('click', run)
    return b
  }
  function resourceList(counts) {
    return Array.isArray(counts) ? counts.map((n,i)=>n?RES[i]+' ×'+n:'').filter(Boolean).join('、') || '无' : '无'
  }

  function playerName(view,p) {
    return view?.players?.[p]?.display_name || '席位 '+(p+1)
  }

  function connect(root,{onView,onActionState,onResize,onPresentation}) {
    let view = null
    let readOnly = true
    let frameKey = ''
    let error = ''
    let heightMode = 'auto'
    let lastHeight = 0
    const feedback = byId('message')
    document.documentElement.dataset.layoutHeight = heightMode

    const draft = window.connectDraft((state, message) => {
      error = message
      onActionState(state)
      showFeedback()
      resize()
    })
    function showFeedback() {
      feedback.textContent = error || (draft.busy ? '行动处理中…' : '')
      feedback.hidden = !feedback.textContent
    }
    function canAct() {
      return !readOnly && !draft.busy && Number.isSafeInteger(view?.phase_seq)
    }
    function submit(type,value) {
      if (!canAct()) return
      const action = view.allowed_actions.find(a => a.action_type === type)
      const choices = action?.payload_schema?.properties?.choice?.oneOf
      if (typeof value !== 'string' || !choices?.some(o => o.const === value)) return
      draft.update(type, {choice:value})
    }
    function receive({source,data}) {
      if (source !== window.parent || !data || typeof data !== 'object') return
      if (data.type === 'layout_mode' && (data.height === 'auto' || data.height === 'allocated')) {
        heightMode = data.height
        document.documentElement.dataset.layoutHeight = heightMode
        if (heightMode === 'auto') {
          lastHeight = 0
          resize(true)
          requestAnimationFrame(() => resize(true))
        } else {
          requestAnimationFrame(() => onResize?.())
        }
        return
      }
      if (data.type === 'view_sync') {
        const next = data.view
        if (!next?.public_state || !Array.isArray(next.players) || !Array.isArray(next.allowed_actions)) return
        const nextReadOnly = data.read_only !== false
        const contextChanged = next.room_id !== view?.room_id || next.viewer_id !== view?.viewer_id || nextReadOnly !== readOnly
        // 重发同一帧（例如只变了回放倍速）应保留未提交的表单。
        const key = JSON.stringify(next)
        const changed = frameKey !== key
        if (changed) frameKey = key
        view = next
        readOnly = nextReadOnly
        if (changed || contextChanged) {
          error = ''
          onView(view,{readOnly,contextChanged})
          showFeedback()
          resize()
        }
        const speed = Number.isFinite(data.speed) && data.speed > 0 ? data.speed : 1
        onPresentation?.(data.presentation || null,speed)
      }
    }
    function resize(force = false) {
      onResize?.()
      if (heightMode !== 'auto') return
      const height = Math.ceil(root.getBoundingClientRect().height)
      if (Number.isFinite(height) && height > 0 && (force || lastHeight === 0 || Math.abs(height - lastHeight) >= 2)) {
        lastHeight = height
        window.parent.postMessage({type:'resize',height},'*')
      }
    }

    window.addEventListener('message',receive)
    if (typeof ResizeObserver === 'function') new ResizeObserver(() => resize()).observe(root)
    window.addEventListener('resize',() => resize())
    window.parent.postMessage({ type: 'ready' }, '*')
    requestAnimationFrame(() => resize())
    return {canAct,submit}
  }

  return {byId,elem,button,playerName,resourceList,SEAT_COLOR,RES,connect}
})()
