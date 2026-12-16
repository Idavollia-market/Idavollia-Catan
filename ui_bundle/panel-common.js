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
    let frame = 0
    let frameKey = ''
    let pending = null
    let error = ''
    let requestNumber = 0
    let lastHeight = 0
    const feedback = byId('message')

    function showFeedback() {
      feedback.textContent = error || (pending ? '正在等待裁决…' : '')
      feedback.hidden = !feedback.textContent
    }
    function canAct() {
      return !readOnly && !pending && Number.isSafeInteger(view?.phase_seq)
    }
    function submit(type,value) {
      if (!canAct()) return
      const action = view.allowed_actions.find(a => a.action_type === type)
      const choices = action?.payload_schema?.properties?.choice?.oneOf
      if (typeof value !== 'string' || !choices?.some(o => o.const === value)) return
      const id = window.crypto?.randomUUID?.() || 'catan-'+root.id+'-'+Date.now().toString(36)+'-'+(++requestNumber)
      pending = {id,frame,ack:false}
      error = ''
      onActionState()
      showFeedback()
      window.parent.postMessage({type:'action_submit',request_id:id,action_type:type,
        payload:{choice:value},expected_phase_seq:view.phase_seq},'*')
    }
    function receive({source,data}) {
      if (source !== window.parent || !data || typeof data !== 'object') return
      if (data.type === 'view_sync') {
        const next = data.view
        if (!next?.public_state || !Array.isArray(next.players) || !Array.isArray(next.allowed_actions)) return
        const nextReadOnly = data.read_only !== false
        const contextChanged = next.room_id !== view?.room_id || next.viewer_id !== view?.viewer_id || nextReadOnly !== readOnly
        // 重发同一帧（例如只变了回放倍速）应保留未提交的表单，也不能解除已提交动作的锁。
        const key = JSON.stringify(next)
        const changed = frameKey !== key
        if (changed) { frame++; frameKey=key }
        if (contextChanged || (pending?.ack && frame > pending.frame)) pending = null
        view = next
        readOnly = nextReadOnly
        if (changed || contextChanged) {
          error = ''
          onView(view,{readOnly,contextChanged})
          showFeedback()
        }
        const speed = Number.isFinite(data.speed) && data.speed > 0 ? data.speed : 1
        onPresentation?.(data.presentation || null,speed)
      } else if (data.type === 'action_result' && pending && data.request_id === pending.id) {
        if (data.ok === true) {
          pending.ack = true
          if (frame === pending.frame) return
        } else {
          error = String(data.error || '动作未获接受，请按当前棋盘重新选择。')
        }
        pending = null
        onActionState()
        showFeedback()
      }
    }
    function resize() {
      onResize?.()
      const height = Math.ceil(root.getBoundingClientRect().height)
      if (height > 0 && height !== lastHeight) {
        lastHeight = height
        window.parent.postMessage({type:'resize',height},'*')
      }
    }

    window.addEventListener('message',receive)
    if (typeof ResizeObserver === 'function') new ResizeObserver(resize).observe(root)
    window.addEventListener('resize',resize)
    window.parent.postMessage({type:'ready'},'*')
    requestAnimationFrame(resize)
    return {canAct,submit}
  }

  return {byId,elem,button,playerName,resourceList,SEAT_COLOR,RES,connect}
})()
