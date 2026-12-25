/** 卡坦岛账本。展示当前投影中的得分、库存和获准查看的手牌，按资源行预填领取或弃牌。 */
(() => {
  'use strict'

  const {byId,elem,button,resourceList,SEAT_COLOR,RES,connect} = window.CatanPanel
  const sheet = byId('sheet')
  const RES_COLOR = ['#417350','#b96e4b','#8ba65d','#d2a944','#7d8990']
  const DEV = ['骑士','道路建设','丰收','垄断','胜利点']
  const buttons = ['seats','stock']
  let view = null
  let readOnly = true
  let tab = 'seats'
  let privateShown = false
  let selectedStockViewer = ''
  const getBoard = () => view.public_state
  const playerName = p => window.CatanPanel.playerName(view,p)

  function updateTab() {
    for (const name of buttons) {
      const el=byId('tab-'+name)
      el.setAttribute('aria-selected',String(name===tab))
      el.tabIndex=name===tab ? 0 : -1
    }
    sheet.setAttribute('aria-labelledby','tab-'+tab)
  }
  function goTab(name) {
    if (name!=='stock') privateShown=false
    tab=name
    updateTab(); renderSheet()
  }
  for (const [index,name] of buttons.entries()) {
    const el=byId('tab-'+name)
    el.addEventListener('click',()=>goTab(name))
    el.addEventListener('keydown',e=>{
      const offset=e.key==='ArrowRight' ? 1 : e.key==='ArrowLeft' ? -1 : 0
      if (!offset) return
      e.preventDefault()
      const next=buttons[(index+offset+buttons.length)%buttons.length]
      goTab(next); byId('tab-'+next).focus()
    })
  }
  function renderSeats() {
    const state=getBoard()
    sheet.append(elem('h2','','玩家'))
    for (const [p,seat] of (view.players || []).entries()) {
      const score=state.scores?.[p] || {}
      const row=elem('div','seat'); row.dataset.anchor='seat:'+seat.actor_id
      const heading=elem('div','seat-heading')
      const swatch=elem('span','swatch'); swatch.style.backgroundColor=SEAT_COLOR[p%SEAT_COLOR.length]
      const isActive=view.active_speaker_id===seat.actor_id
      heading.append(swatch,elem('span','',seat.display_name+(isActive?' · 行动中':'')),elem('strong','',(score.points ?? 0)+' 分'))
      let details='资源 '+(score.cards ?? 0)+' · 发展牌 '+(score.dev ?? 0)+' · 骑士 '+(score.knights ?? 0)+' · 商路 '+(score.length ?? 0)
      if (state.special?.cloth) details+=' · 布匹 '+state.special.cloth[p]
      if (state.road_award===p) details+=' · 最长商路'
      if (state.army_award===p) details+=' · 最大军队'
      row.append(heading,elem('p','hint',details)); sheet.append(row)
    }
    const special=state.special || {}
    if (Array.isArray(special.fleets)) {
      sheet.append(elem('h3','','海盗堡垒'))
      for (const f of special.fleets) {
        sheet.append(elem('p','copy',playerName(f.owner)+' · 军舰 '+f.warships+' · '+(f.shields?'剩余 '+f.shields+' 层防御':'已收复')))
      }
    }
    if (Array.isArray(special.wonders)) {
      sheet.append(elem('h3','','卡坦奇观'))
      for (const w of special.wonders) {
        const item=elem('div','wonder')
        const owner=Number.isInteger(w.owner)?playerName(w.owner)+' · 第 '+w.stage+' 阶':'尚未认领'
        item.append(elem('b','',w.name+' · '+owner),elem('p','hint',w.requirement || ''),
          elem('p','hint','每阶：'+resourceList(w.cost))); sheet.append(item)
      }
    }
    if (special.summary) sheet.append(elem('p','copy',special.summary))
  }
  function inventory(headers,rows) {
    const table=elem('table','inventory')
    const head=table.createTHead().insertRow()
    for (const h of headers) {
      const th=elem('th','',h); th.scope='col'; head.append(th)
    }
    const body=table.createTBody()
    for (const row of rows) {
      const tr=body.insertRow()
      row.values.forEach((v,i)=>{
        const td=tr.insertCell()
        if (i===0 && row.color) {
          const color=elem('span','token'); color.style.backgroundColor=row.color; td.append(color)
        }
        td.append(document.createTextNode(String(v)))
      })
    }
    return table
  }
  function renderStock() {
    const state=getBoard(), priv=view.private_state || {}
    let stock=priv, title='我的手牌'
    sheet.append(elem('h2','','库存'))
    if (priv.all_players) {
      const choices=(view.players || []).filter(seat=>Object.hasOwn(priv.all_players,seat.actor_id))
      const select=elem('select')
      select.setAttribute('aria-label','授权查看的玩家')
      for (const seat of choices) {
        const o=elem('option','',seat.display_name); o.value=seat.actor_id; select.append(o)
      }
      if (choices.some(s=>s.actor_id===selectedStockViewer)) select.value=selectedStockViewer
      else selectedStockViewer=select.value
      select.addEventListener('change',()=>{selectedStockViewer=select.value;privateShown=false;renderSheet()})
      const control=elem('div','selection'); control.append(elem('span','hint','授权视角'),select); sheet.append(control)
      stock=Object.hasOwn(priv.all_players,selectedStockViewer) ? priv.all_players[selectedStockViewer] : {}
      title='该席手牌'
    }
    const owns=Array.isArray(stock.hand)
    if (owns) {
      const toggle=button(privateShown?'收起'+title:'查看'+title,'option',()=>{
        privateShown=!privateShown; renderSheet()
      })
      toggle.setAttribute('aria-expanded',String(privateShown))
      sheet.append(toggle)
    }
    const reveal=owns && privateShown
    const headers=reveal?['资源','银行',title]:['资源','银行']
    const table=inventory(headers,RES.map((name,i)=>({
      color:RES_COLOR[i],values:reveal?[name,state.bank?.[i] ?? 0,stock.hand[i]]:[name,state.bank?.[i] ?? 0]
    })))
    const action=!readOnly && view.allowed_actions.find(a=>['discard','choose_gold','choose_plenty'].includes(a.action_type))
    if (action) {
      const choices=action.payload_schema?.properties?.choice?.oneOf || []
      const header=elem('th','',action.label)
      header.scope='col'
      table.tHead.rows[0].append(header)
      for (const [i,row] of Array.from(table.tBodies[0].rows).entries()) {
        const cell=row.insertCell()
        const option=choices.find(o=>o.const===i+':0')
        if (!option) continue
        const take=button(action.action_type==='discard'?'弃置':'领取','resource-action',
          ()=>session.submit(action.action_type,option.const))
        take.setAttribute('aria-label',option.title || action.label+' · '+RES[i])
        take.disabled=!session.canAct()
        cell.append(take)
      }
    }
    sheet.append(table)
    sheet.append(elem('p','copy','剩余发展牌：'+(state.dev_left ?? 0)))
    if (reveal) {
      if (stock.construction) {
        const free = ['free_route','setup_site','setup_route'].includes(view.phase)
        const acting = !readOnly && view.active_speaker_id===view.viewer_id
        sheet.append(elem('h3','','建造计划 · '+(free?'免费放置':state.special_build?'特别建造':'付费建造')))
        const keys = ['road','ship','settlement','city']
        const names = ['道路','船只','村庄','城市']
        const {cost,left} = stock.construction
        for (const [i,key] of keys.entries()) {
          if (key==='ship' && state.scenario===0) continue
          const need = cost[i].map((n,j)=>Math.max(0,n-stock.hand[j]))
          const opts = acting && view.allowed_actions.find(a=>a.action_type===key)?.payload_schema?.properties?.choice?.oneOf
          const eligible = !free || (view.phase==='setup_site' ? key==='settlement' : i<2)
          const status = !left[i] ? '棋子用尽' :
            acting && opts?.length ? opts.length+' 处可建' :
            !eligible ? '本阶段不可建' :
            !free && need.some(Boolean) ? '缺 '+resourceList(need) :
            !acting || (!free && view.phase!=='build') ? '等待建造阶段' :
            ['无可连接路段','无合法航路','检查路网、间距及剧本限制','无可升级村庄'][i]
          const row = elem('div','build-line')
          row.append(elem('b','',names[i]+' · 余 '+left[i]),elem('small','',free && eligible ? '免费' : resourceList(cost[i])),elem('span','',status))
          sheet.append(row)
        }
      }
      const econ=stock.economy || stock
      if (econ.receipt) sheet.append(elem('p','copy',econ.receipt))
      sheet.append(elem('h3','','发展牌 · 总分 '+stock.points))
      const held=DEV.flatMap((name,i)=>(stock.dev?.[i] || stock.fresh?.[i])?
        [{values:[name,stock.dev?.[i] ?? 0,stock.fresh?.[i] ?? 0]}]:[])
      if (held.length) sheet.append(inventory(['牌名','已有','本轮新得'],held))
      else sheet.append(elem('p','hint','暂无发展牌。'))
    }
    const special=state.special || {}
    if (Number.isInteger(special.reserve)) {
      sheet.append(elem('h3','','公共布匹：'+special.reserve+' 匹'))
      const villages=(special.marks || []).filter(m=>m.kind==='village')
      if (villages.length) sheet.append(elem('p','copy','尚有布匹的村落：'+villages.filter(v=>v.stock>0).length+'／'+villages.length))
    }
    if (Array.isArray(special.stored_ports)) {
      const rows=special.stored_ports.flatMap((ports,p)=>{
        const types=ports.map((n,i)=>n?(RES[i] || '通用')+'港 ×'+n:'').filter(Boolean)
        return types.length?[{values:[playerName(p),types.join('、')]}]:[]
      })
      if (rows.length) {sheet.append(elem('h3','','待安置的港口'),inventory(['玩家','港口'],rows))}
    }
  }
  function renderSheet() {
    sheet.replaceChildren()
    if (!view) return
    if (tab==='seats') renderSeats()
    else renderStock()
  }

  function stockScope(v) {
    const stock=v?.private_state
    if (stock?.all_players) return 'authorized'
    return Array.isArray(stock?.hand) ? 'player' : 'public'
  }
  const session=connect(byId('ledger'),{
    onView(next,context) {
      const allowedSeats=next.private_state?.all_players
      if (context.contextChanged || stockScope(next)!==stockScope(view) ||
        (selectedStockViewer && !Object.hasOwn(allowedSeats || {},selectedStockViewer))) {
        privateShown=false
        selectedStockViewer=''
      }
      if (context.contextChanged) tab='seats'
      readOnly=context.readOnly
      view=next
      byId('access').hidden=!readOnly
      updateTab()
      renderSheet()
    },
    onActionState:renderSheet
  })
})()
