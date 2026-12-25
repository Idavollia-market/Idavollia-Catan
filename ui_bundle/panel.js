/** 卡坦岛沙盒棋盘。只绘制宿主投影并预填其中列出的选项；地形、手牌与动作均以当前帧为准。 */
(() => {
  'use strict'

  const {byId,elem,button,resourceList,SEAT_COLOR,RES,connect} = window.CatanPanel
  const canvas = byId('board')
  const viewport = byId('viewport')
  const sheet = byId('sheet')
  const ctx = canvas.getContext('2d')
  const paper = document.createElement('canvas')
  const atlas = paper.getContext('2d')
  const SQRT3 = Math.sqrt(3)
  const U = [[0,-2],[1,-1],[1,1],[0,2],[-1,1],[-1,-1]]
  const TERRAIN = ['森林','丘陵','牧场','麦田','矿山','金矿','沙漠','海域','外海','骷髅海','布匹岛','迷雾']
  const TILE_COLOR = ['#75954d','#cd9467','#aec47b','#d4b45e','#9c9b85','#d4af50','#d7bd81','#569ba4','#55828a','#417b86','#ad985c','#9ba7a2']
  const LOC = {settlement:'node',city:'node',road:'edge',ship:'edge',move_ship:'edge',lift_ship:'edge',
    start_port:'edge',gift_port:'edge',move_robber:'tile',move_pirate:'tile'}
  const AREA = {node:'交点',edge:'边',tile:'地块'}
  const PHASE = {setup_site:'开局放置村庄',setup_route:'开局放置商路',port_setup:'布置港口',
    roll:'等待掷骰',build:'交易与建造',free_route:'免费建造',gift_port:'安置港口礼物',
    move_ship_dest:'移动船只',discard:'七点弃牌',gold:'领取资源',hazard:'移动强盗或海盗',steal:'选择劫掠对象',
    plenty:'选择丰收资源',trade_draft:'拟定交易报价',trade_reply:'回应交易报价',over:'对局结束'}
  const PIPS = [[],[4],[0,8],[0,4,8],[0,2,6,8],[0,2,4,6,8],[0,2,3,5,6,8]]
  const emptyGeometry = () => ({tiles:[],nodes:[],edges:[],edgeTiles:[],nodeTiles:[],bounds:[-6,-6,6,6]})
  const camera = {zoom:1, dx:0, dy:0, w:0, h:0, dpr:1, scale:1, ox:0, oy:0}
  let view = null
  let geometry = emptyGeometry()
  let cachedLayout = null
  let readOnly = true
  let groups = []
  let active = ''
  let draftChoice = null
  let numberedListOpen = false
  let hover = null
  let inspected = null
  let pointKey = null
  let drag = null
  let effects = []
  let speed = 1
  let paintId = 0
  let lastSizeKey = ''
  let dirty = true
  const textures = []
  const getBoard = () => view ? view.public_state : {}
  const selectedGroup = () => groups.find(g => g.type === active)
  const currentMember = () => (view?.players || []).find(s => s.actor_id === view?.active_speaker_id)
  const canAct = () => session.canAct()
  const coordKey = (x,y) => x + ',' + y
  const sideKey = (a,b) => a < b ? a + ':' + b : b + ':' + a
  const world = (x,y) => ({x:x*SQRT3,y})
  const midpoint = (a,b) => ({x:(a.x+b.x)/2,y:(a.y+b.y)/2})

  function layoutForTiles(tiles) {
    const key=tiles.map(t=>coordKey(t.x,t.y)).join('|')
    if (cachedLayout?.key===key) return cachedLayout
    const nodes=[], edges=[], byNode=new Map(), byEdge=new Map()
    // 与 build.rs 一致，地格先后和顺时针方向决定共享交点、边的首次编号。
    for (const tile of tiles) {
      const corners=U.map(([dx,dy])=>{
        const x=tile.x+dx, y=tile.y+dy, k=coordKey(x,y)
        if (!byNode.has(k)) {byNode.set(k,nodes.length); nodes.push([x,y])}
        return byNode.get(k)
      })
      corners.forEach((a,i)=>{
        const b=corners[(i+1)%6], k=sideKey(a,b)
        if (!byEdge.has(k)) {byEdge.set(k,edges.length); edges.push([a,b])}
      })
    }
    cachedLayout={key,nodes,edges,geometry:buildGeometry({tiles,nodes,edges})}
    return cachedLayout
  }
  function expandBoard(board) {
    if (typeof board.board_rows!=='string') return {state:board,geometry:buildGeometry(board)}
    const [terrain,sites,links,docks]=JSON.parse(board.board_rows)
    const tiles=terrain.map(([x,y,k,n,n2])=>({x,y,k,n,n2}))
    const layout=layoutForTiles(tiles)
    const buildings=Array(layout.nodes.length).fill(null)
    const routes=Array(layout.edges.length).fill(null)
    const ports=Array(layout.edges.length).fill(null)
    for (const [i,owner,city] of sites) buildings[i]={owner,city}
    for (const [i,owner,ship,warship] of links) routes[i]={owner,ship,warship}
    for (const [i,kind] of docks) ports[i]=kind
    return {state:{...board,tiles,nodes:layout.nodes,edges:layout.edges,buildings,routes,ports},geometry:layout.geometry}
  }
  function buildGeometry(state) {
    if (!state.tiles?.length) return emptyGeometry()
    const tiles = state.tiles.map(t => world(t.x,t.y))
    const nodes = state.nodes.map(([x,y]) => world(x,y))
    const edges = state.edges.map(([a,b]) => midpoint(nodes[a],nodes[b]))
    const byNode = new Map(state.nodes.map(([x,y],i) => [coordKey(x,y), i]))
    const byEdge = new Map(state.edges.map(([a,b],i) => [sideKey(a,b), i]))
    const edgeTiles = edges.map(() => [])
    const nodeTiles = nodes.map(() => [])
    state.tiles.forEach((t,i) => {
      const corners = U.map(([dx,dy]) => byNode.get(coordKey(t.x+dx,t.y+dy)))
      corners.forEach((n,j) => {
        if (n === undefined) return
        nodeTiles[n].push(i)
        const e = byEdge.get(sideKey(n,corners[(j+1)%6]))
        if (e !== undefined) edgeTiles[e].push(i)
      })
    })
    const xs = nodes.map(p => p.x), ys = nodes.map(p => p.y)
    return {tiles,nodes,edges,edgeTiles,nodeTiles,bounds:[Math.min(...xs),Math.min(...ys),Math.max(...xs),Math.max(...ys)]}
  }
  function place(at,id) {
    return (at === 'node' ? geometry.nodes : at === 'edge' ? geometry.edges : geometry.tiles)[id]
  }
  function screen(p) {
    return {x:camera.ox+p.x*camera.scale,y:camera.oy+p.y*camera.scale}
  }
  function configureCamera() {
    const w = viewport.clientWidth, h = viewport.clientHeight
    if (w < 1 || h < 1) return
    const dpr = Math.min(window.devicePixelRatio || 1, 2.5)
    const sizeKey = [w,h,dpr].join(':')
    if (sizeKey !== lastSizeKey) {
      for (const c of [canvas,paper]) {
        c.width = Math.round(w*dpr)
        c.height = Math.round(h*dpr)
      }
      lastSizeKey = sizeKey
      dirty = true
    }
    Object.assign(camera,{w,h,dpr})
    const [x0,y0,x1,y1] = geometry.bounds
    const pad = Math.min(w,h)*.045
    const base = Math.min((w-pad*2)/(x1-x0 || 1),(h-pad*2)/(y1-y0 || 1))
    camera.scale = base*camera.zoom
    const maxX = Math.max(0,((x1-x0)*camera.scale-w)/2+pad)
    const maxY = Math.max(0,((y1-y0)*camera.scale-h)/2+pad)
    camera.dx = Math.max(-maxX,Math.min(maxX,camera.dx))
    camera.dy = Math.max(-maxY,Math.min(maxY,camera.dy))
    camera.ox = w/2+camera.dx-(x0+x1)/2*camera.scale
    camera.oy = h/2+camera.dy-(y0+y1)/2*camera.scale
    canvas.style.touchAction = camera.zoom > 1 ? 'none' : 'pan-y'
    byId('zoom-in').disabled = camera.zoom >= 3.5
    byId('zoom-out').disabled = camera.zoom <= 1
  }
  function dirtyMap() { dirty = true; queuePaint() }
  function queuePaint() {
    if (!paintId) paintId = requestAnimationFrame(paint)
  }
  function resetCamera() {
    camera.zoom = 1; camera.dx = 0; camera.dy = 0
    dirtyMap()
  }
  function zoomBy(factor, anchor) {
    const next = Math.max(1,Math.min(3.5,camera.zoom*factor))
    const ratio = next/camera.zoom
    camera.dx = camera.dx*ratio+(anchor.x-camera.w/2)*(1-ratio)
    camera.dy = camera.dy*ratio+(anchor.y-camera.h/2)*(1-ratio)
    camera.zoom = next
    dirtyMap()
  }
  function circle(g,x,y,r,fill,stroke,lineWidth=1) {
    g.beginPath(); g.arc(x,y,r,0,Math.PI*2)
    if (fill) { g.fillStyle = fill; g.fill() }
    if (stroke) { g.strokeStyle = stroke; g.lineWidth = lineWidth; g.stroke() }
  }
  function line(g,a,b,color,width) {
    g.beginPath(); g.moveTo(a.x,a.y); g.lineTo(b.x,b.y)
    g.strokeStyle = color; g.lineWidth = width; g.lineCap = 'round'; g.stroke()
  }
  function polygon(g,points,fill,stroke,width) {
    g.beginPath()
    points.forEach(([x,y],i) => i ? g.lineTo(x,y) : g.moveTo(x,y))
    g.closePath()
    if (fill) { g.fillStyle = fill; g.fill() }
    if (stroke) { g.strokeStyle = stroke; g.lineWidth = width; g.lineJoin = 'round'; g.stroke() }
  }
  function label(g,text,x,y,size,color,bold=false) {
    g.fillStyle = color
    g.font = (bold ? '700 ' : '500 ')+size+'px "Microsoft YaHei UI",sans-serif'
    g.textAlign = 'center'; g.textBaseline = 'middle'
    g.fillText(text,x,y+.2)
  }
  function hex(g,x,y,s) {
    g.beginPath()
    U.forEach(([dx,dy],i) => {
      if (i) g.lineTo(x+dx*SQRT3*s,y+dy*s)
      else g.moveTo(x+dx*SQRT3*s,y+dy*s)
    })
    g.closePath()
  }
  function tile(g,t,i) {
    const {x,y} = screen(geometry.tiles[i]), s = camera.scale
    let surface = t.k
    if (t.k === 8) surface = 7
    if (t.k === 9) surface = 8
    if (t.k === 10) surface = getBoard().special?.sand_isles?.includes(i) ? 6 : 5
    g.save()
    hex(g,x,y,s); g.clip()
    g.fillStyle = TILE_COLOR[t.k] || TILE_COLOR[11]
    g.fillRect(x-SQRT3*s,y-2*s,2*SQRT3*s,4*s)
    const image = textures[surface]
    if (image?.complete && image.naturalWidth && t.k !== 11) {
      g.globalAlpha = t.k === 8 ? .43 : .96
      g.drawImage(image,x-SQRT3*s,y-2*s,2*SQRT3*s,4*s)
      g.globalAlpha = 1
    }
    if (t.k === 8 || t.k === 9) {
      g.fillStyle = t.k === 8 ? '#12454a5c' : '#073b4c72'
      g.fillRect(x-SQRT3*s,y-2*s,2*SQRT3*s,4*s)
    }
    if (t.k === 11) {
      g.strokeStyle='#dce8df99'; g.lineWidth=s*.08
      for (const row of [-.75,0,.75]) {
        g.beginPath(); g.moveTo(x-1.45*s,y+row*s)
        g.bezierCurveTo(x-.55*s,y+(row-.35)*s,x+.35*s,y+(row+.35)*s,x+1.45*s,y+row*s); g.stroke()
      }
    }
    g.restore()
    hex(g,x,y,s); g.strokeStyle = t.k === 8 ? '#6f9c9273' : '#354f41a8'
    g.lineWidth = Math.max(.6,s*.04); g.stroke()
    if (t.n) {
      const double = t.n2 > 0
      const r = s*(double ? .84 : .7)
      circle(g,x,y+.09*s,r,'#574731a8')
      circle(g,x,y,r,'#f6e6ba','#917746',Math.max(.75,s*.048))
      const red = t.n === 6 || t.n === 8
      label(g,double ? t.n+'/'+t.n2 : t.n,x,y-.07*s,s*(double ? .61 : .84),red ? '#a73e2e' : '#3b3224',true)
      const count = 6-Math.abs(7-t.n)
      if (!double && count > 0) {
        for (let j=0;j<count;j++) circle(g,x+(j-(count-1)/2)*.15*s,y+.35*s,.047*s,red ? '#a73e2e' : '#514532')
      }
    } else if (t.k === 10) {
      label(g,'布',x,y,s*.82,'#60482b',true)
    }
  }
  function drawPort(g,edge,kind) {
    const p = geometry.edges[edge]
    const sea = geometry.edgeTiles[edge]?.find(i => [7,8,9].includes(getBoard().tiles[i].k))
    if (!p || sea === undefined) return
    const s = camera.scale
    const near = geometry.tiles[sea]
    const base = screen(p)
    const w = screen({x:p.x+(near.x-p.x)*.50,y:p.y+(near.y-p.y)*.50})
    line(g,base,w,'#674d33',Math.max(1.2,s*.13))
    circle(g,w.x,w.y,s*.55,'#e5d6ab','#795c3c',s*.067)
    label(g,kind===5 ? '3∶1' : RES[kind]?.slice(0,1) || '港',w.x,w.y,s*(kind===5 ? .44 : .57),'#3d3428',true)
  }
  function drawRoute(g,r,i,center) {
    const edge = getBoard().edges[i]
    if (!edge) return
    const [a,b] = edge.map(v => screen(geometry.nodes[v]))
    const s=camera.scale, color=SEAT_COLOR[r.owner%SEAT_COLOR.length]
    const c=center || midpoint(a,b)
    g.save(); g.translate(c.x,c.y)
    let angle = Math.atan2(b.y-a.y,b.x-a.x)
    if (angle > Math.PI/2 || angle < -Math.PI/2) angle += Math.PI
    g.rotate(angle)
    if (r.ship) {
      polygon(g,[[-.86*s,.04*s],[.83*s,.02*s],[.51*s,.34*s],[-.55*s,.34*s]],color,'#382f28',.085*s)
      polygon(g,[[-.05*s,.02*s],[-.05*s,-.62*s],[.54*s,.02*s]],r.warship ? '#3c3d3e' : '#fbf0d2','#443d30',.045*s)
      if (r.warship) line(g,{x:-.49*s,y:-.20*s},{x:-.1*s,y:-.13*s},'#2c3133',.16*s)
    } else {
      const a={x:-.73*s,y:0}, b={x:.73*s,y:0}
      line(g,a,b,'#44382e',.43*s); line(g,a,b,color,.27*s)
    }
    g.restore()
  }
  function drawBuilding(g,b,i) {
    const {x,y}=screen(geometry.nodes[i]), s=camera.scale
    const outline = b.city
      ? [[-.68,.45],[-.68,-.14],[-.29,-.48],[.05,-.18],[.05,-.52],[.38,-.82],[.71,-.52],[.71,.45]]
      : [[-.52,.43],[-.52,-.10],[0,-.59],[.52,-.10],[.52,.43]]
    polygon(g,outline.map(([dx,dy])=>[x+s*dx,y+s*dy]),SEAT_COLOR[b.owner%SEAT_COLOR.length],'#332f25',Math.max(.85,.10*s))
    if (b.city) line(g,{x:x+.09*s,y:y+.34*s},{x:x+.09*s,y:y-.12*s},'#44392cf0',s*.065)
  }
  function blockerCenter(id) {
    const t=getBoard().tiles[id], p=screen(geometry.tiles[id]), s=camera.scale
    return {x:p.x+(t.n ? .87*s : 0), y:p.y+(t.n ? -.83*s : 0)}
  }
  function drawBlocker(g,id,pirate,center) {
    if (!Number.isInteger(id) || !geometry.tiles[id]) return
    const {x,y}=center || blockerCenter(id), s=camera.scale
    if (pirate) {
      polygon(g,[[x-.69*s,y+.11*s],[x+.7*s,y+.11*s],[x+.38*s,y+.49*s],[x-.41*s,y+.49*s]],'#3c322c','#ead9ac',.075*s)
      polygon(g,[[x-.12*s,y+.07*s],[x-.12*s,y-.68*s],[x+.47*s,y+.07*s]],'#303334','#efe2bf',.07*s)
    } else {
      circle(g,x,y-.49*s,.26*s,'#353735','#e2d8b5',.075*s)
      polygon(g,[[x-.17*s,y-.23*s],[x+.17*s,y-.23*s],[x+.48*s,y+.48*s],[x-.48*s,y+.48*s]],'#353735','#e2d8b5',.075*s)
    }
  }
  function drawMark(g,mark) {
    const pos=place(mark.at,mark.id)
    if (!pos) return
    const s=camera.scale, {x,y}=screen(pos)
    const markLabel=String(mark.label || '')
    const owner=Number.isInteger(mark.owner) ? SEAT_COLOR[mark.owner] : '#ede2be'
    let text, fill, ink='#352f27'
    if (mark.kind === 'village') {
      text=String(mark.number); fill=mark.stock ? '#813e51' : '#685763'; ink='#fff2d9'
    } else if (mark.kind === 'gift_port') { text='港'; fill='#c3d8ce' }
    else if (mark.kind === 'gift_dev') { text='牌'; fill='#e3d1a7' }
    else if (mark.kind === 'gift_point') { text='★'; fill='#ebbd68' }
    else if (markLabel.includes('堡垒')) { text=markLabel.replace('堡垒','').trim() || '堡'; fill=owner }
    else if (markLabel.includes('登岸')) { text='岸'; fill=owner }
    else if (markLabel.includes('禁建')) { text='×'; fill='#e5c9ae' }
    else if (markLabel.includes('停战')) { text='⚐'; fill='#efe5c3' }
    else { text=markLabel.slice(0,1) || '◆'; fill='#ebe0bc' }
    const r = s*(mark.at === 'tile' ? .56 : .49)
    circle(g,x,y,r,fill,'#54432f',Math.max(.7,s*.065))
    label(g,text,x,y,s*(text.length>1 ? .45 : .57),ink,true)
  }
  function drawBase() {
    const dpr=camera.dpr
    atlas.setTransform(dpr,0,0,dpr,0,0)
    atlas.clearRect(0,0,camera.w,camera.h)
    const state=getBoard()
    if (!state.tiles?.length) return
    state.tiles.forEach((t,i)=>tile(atlas,t,i))
    state.ports.forEach((kind,i)=>{ if (Number.isInteger(kind)) drawPort(atlas,i,kind) })
    state.routes.forEach((r,i)=>{ if (r && !isMoving('edge',i)) drawRoute(atlas,r,i) })
    state.buildings.forEach((b,i)=>{ if (b) drawBuilding(atlas,b,i) })
    for (const mark of state.special?.marks || []) drawMark(atlas,mark)
    if (!isMoving('tile',state.robber)) drawBlocker(atlas,state.robber,false)
    if (!isMoving('tile',state.pirate)) drawBlocker(atlas,state.pirate,true)
  }

  function spatialChoices() {
    return canAct() ? selectedGroup()?.opts.filter(o => o.pos) || [] : []
  }
  function markLocation(g,at,id,focus,animated=0) {
    const p=place(at,id)
    if (!p) return
    const c=screen(p), s=camera.scale
    const width = Math.max(1.05,s*(focus ? .15 : .09))
    g.save()
    if (animated>0) {
      const r = s*(.75+1.20*animated)
      g.globalAlpha = 1-animated*.75
      circle(g,c.x,c.y,r,null,'#f8ebad',Math.max(2,s*.14))
    }
    if (at === 'edge') {
      const [a,b] = getBoard().edges[id].map(n=>screen(geometry.nodes[n]))
      const dx=(b.x-a.x)*.26, dy=(b.y-a.y)*.26
      const start={x:c.x-dx,y:c.y-dy}, stop={x:c.x+dx,y:c.y+dy}
      line(g,start,stop,'#344b3a',width*2.25)
      line(g,start,stop,focus ? '#fff9c9' : '#eec476',width*1.25)
      if (focus) circle(g,c.x,c.y,Math.max(2,s*.14),'#f7f2c7')
    } else if (at === 'node') {
      const r = Math.max(3.15,s*(focus ? .38 : .25))
      circle(g,c.x,c.y,r,focus ? '#fff6b4' : '#f0c379','#344638',width)
      if (focus) circle(g,c.x,c.y,r+width*1.7,null,'#ffedaa',width*.69)
    } else {
      hex(g,c.x,c.y,s*.9); g.strokeStyle='#394b37'; g.lineWidth=width*2.4; g.stroke()
      hex(g,c.x,c.y,s*.9); g.strokeStyle=focus ? '#fff6b4' : '#f4c579'; g.lineWidth=width*1.25; g.stroke()
    }
    g.restore()
  }
  function paint(now) {
    paintId=0
    configureCamera()
    if (!camera.w || !camera.h || !ctx || !atlas) return
    if (dirty) { drawBase(); dirty=false }
    ctx.setTransform(camera.dpr,0,0,camera.dpr,0,0)
    ctx.clearRect(0,0,camera.w,camera.h)
    ctx.drawImage(paper,0,0,camera.w,camera.h)
    const options=spatialChoices()
    for (const option of options) markLocation(ctx,option.pos.at,option.pos.id,false)
    const selected=hover?.pos || inspected
    if (selected) markLocation(ctx,selected.at,selected.id,true)
    if (effects.length) {
      let moving=false
      for (const effect of effects) {
        const progress = Math.min(1, Math.max(0,(now-effect.start)/effect.duration))
        if (progress<1) moving=true
        if (effect.kind==='move') drawMovingPiece(effect,progress)
        else if (progress<1) markLocation(ctx,effect.at,effect.id,true,Math.max(.01,progress))
      }
      if (moving) queuePaint()
    }
  }
  function isMoving(at,id) {
    return effects.some(e=>e.kind==='move' && e.at===at && e.id===id)
  }
  function drawMovingPiece(effect,progress) {
    const {at,id,from}=effect
    const pos=i=>at==='edge' ? screen(geometry.edges[i]) : blockerCenter(i)
    const a=pos(from), b=pos(id), t=progress*progress*(3-2*progress)
    const center={x:a.x+(b.x-a.x)*t,y:a.y+(b.y-a.y)*t}
    if (at==='edge') drawRoute(ctx,getBoard().routes[id],id,center)
    else drawBlocker(ctx,id,id===getBoard().pirate,center)
  }
  function distanceToSegment(p,a,b) {
    const dx=b.x-a.x,dy=b.y-a.y
    const t=Math.min(1,Math.max(0,((p.x-a.x)*dx+(p.y-a.y)*dy)/(dx*dx+dy*dy || 1)))
    return Math.hypot(p.x-a.x-t*dx,p.y-a.y-t*dy)
  }
  function hitDistance(at,id,pt) {
    const w=place(at,id)
    if (!w) return Infinity
    const p=screen(w), dx=Math.abs(pt.x-p.x), dy=Math.abs(pt.y-p.y), s=camera.scale
    if (at === 'tile') {
      return dx<=SQRT3*s && dy+dx/SQRT3<=2*s ? Math.hypot(dx,dy) : Infinity
    }
    if (at === 'edge') {
      const [a,b]=getBoard().edges[id].map(n=>screen(geometry.nodes[n]))
      const d=distanceToSegment(pt,a,b)
      return d<=Math.max(5,s*.53) ? d+.15*Math.hypot(dx,dy) : Infinity
    }
    const d=Math.hypot(dx,dy)
    return d<=Math.max(6,s*.61) ? d : Infinity
  }
  function nearest(options,pt) {
    let match=null, best=Infinity
    for (const o of options) {
      const d=hitDistance(o.pos.at,o.pos.id,pt)
      if (d<best) { best=d;match=o }
    }
    return match
  }
  function inspectAt(pt) {
    const state=getBoard()
    const positions=[]
    for (const m of state.special?.marks || []) positions.push({at:m.at,id:m.id})
    state.buildings?.forEach((b,id)=>{if (b) positions.push({at:'node',id})})
    state.routes?.forEach((r,id)=>{if (r) positions.push({at:'edge',id})})
    state.ports?.forEach((p,id)=>{if (Number.isInteger(p)) positions.push({at:'edge',id})})
    const marked=nearest(positions.map(pos=>({pos})),pt)
    if (marked) return marked.pos
    return nearest(geometry.tiles.map((_,id)=>({pos:{at:'tile',id}})),pt)?.pos || null
  }
  function tileName(id) {
    const t=getBoard().tiles[id]
    if (!t) return ''
    return (TERRAIN[t.k] || '地块')+(t.n ? ' '+t.n+(t.n2 ? '/'+t.n2 : '') : '')
  }
  function playerName(p) { return window.CatanPanel.playerName(view,p) }
  function describe(pos) {
    const {at,id}=pos, state=getBoard(), parts=[]
    for (const m of state.special?.marks || []) {
      if (m.at!==at || m.id!==id) continue
      let text=m.label || ''
      if (Number.isInteger(m.owner)) text=playerName(m.owner)+' · '+text
      if (m.kind==='village' && m.traders?.length) text+=' · 已通商 '+m.traders.map(playerName).join('、')
      parts.push(text)
    }
    if (at==='tile') {
      parts.push(tileName(id))
      if (state.robber===id) parts.push('强盗')
      if (state.pirate===id) parts.push('海盗')
    } else if (at==='node') {
      const building=state.buildings[id]
      if (building) parts.push(playerName(building.owner)+'的'+(building.city ? '城市':'村庄'))
      parts.push(geometry.nodeTiles[id].map(tileName).join('／'))
    } else {
      const route=state.routes[id], port=state.ports[id]
      if (route) parts.push(playerName(route.owner)+'的'+(route.warship?'军舰':route.ship?'船':'道路'))
      if (Number.isInteger(port)) parts.push((RES[port] || '通用')+'港')
      parts.push(geometry.edgeTiles[id].map(tileName).join('／'))
    }
    return AREA[at]+' '+(id+1)+' · '+parts.filter(Boolean).join(' · ')
  }
  function mapNote() {
    let note=''
    if (hover) note=hover.title
    else if (inspected) note=describe(inspected)
    else if (spatialChoices().length) {
      const group=selectedGroup(), at=spatialChoices()[0].pos.at
      note=group.label+' · 点选亮起的'+AREA[at]
    }
    const el=byId('map-note')
    if (el.textContent!==note) el.textContent=note
    el.hidden=!note
    canvas.style.cursor=drag?.moved ? 'grabbing' : hover ? 'pointer' : camera.zoom>1 ? 'grab' : 'default'
  }
  function localPoint(e) {
    const rect=canvas.getBoundingClientRect()
    return {x:e.clientX-rect.left,y:e.clientY-rect.top}
  }
  function setHover(option) {
    hover=option
    pointKey=option?.value || null
    mapNote(); queuePaint()
  }
  canvas.addEventListener('pointerdown',e=>{
    if (!geometry.tiles.length || e.button!==0 || drag) return
    const p=localPoint(e)
    drag={id:e.pointerId,x:p.x,y:p.y,dx:camera.dx,dy:camera.dy,moved:false}
    if (canvas.setPointerCapture) canvas.setPointerCapture(e.pointerId)
  })
  canvas.addEventListener('pointermove',e=>{
    if (!geometry.tiles.length) return
    const p=localPoint(e)
    if (drag && e.pointerId===drag.id) {
      const dx=p.x-drag.x,dy=p.y-drag.y
      if (Math.hypot(dx,dy)>5) drag.moved=true
      if (drag.moved && camera.zoom>1) {
        camera.dx=drag.dx+dx; camera.dy=drag.dy+dy; hover=null; mapNote(); dirtyMap()
      }
    } else if (e.pointerType!=='touch') setHover(nearest(spatialChoices(),p))
  })
  canvas.addEventListener('pointerup',e=>{
    if (!drag || drag.id!==e.pointerId) return
    const moved=drag.moved
    drag=null
    if (canvas.hasPointerCapture?.(e.pointerId)) canvas.releasePointerCapture(e.pointerId)
    if (moved) { mapNote(); return }
    const p=localPoint(e)
    const hit=nearest(spatialChoices(),p)
    if (hit) submit(active,hit.value)
    else { inspected=inspectAt(p); setHover(null) }
  })
  canvas.addEventListener('pointercancel',()=>{drag=null;setHover(null)})
  canvas.addEventListener('pointerleave',()=>{ if (!drag) setHover(null) })
  canvas.addEventListener('wheel',e=>{
    if (!e.ctrlKey || !geometry.tiles.length) return
    e.preventDefault()
    zoomBy(e.deltaY<0?1.2:1/1.2,localPoint(e))
  },{passive:false})
  canvas.addEventListener('keydown',e=>{
    const opts=spatialChoices()
    if (!opts.length) return
    const selected=opts.find(o=>o.value===pointKey)
    if (e.key==='Enter' || e.key===' ') {
      e.preventDefault()
      if (selected) submit(active,selected.value)
      else setHover(opts[0])
      return
    }
    const directions={ArrowRight:[1,0],ArrowLeft:[-1,0],ArrowDown:[0,1],ArrowUp:[0,-1]}
    const dir=directions[e.key]
    if (!dir) return
    e.preventDefault()
    if (!selected) { setHover(opts[0]); return }
    const p=place(selected.pos.at,selected.pos.id)
    let next=null, best=Infinity
    for (const o of opts) {
      const w=place(o.pos.at,o.pos.id)
      const dx=w.x-p.x, dy=w.y-p.y, forward=dx*dir[0]+dy*dir[1]
      if (forward<=.01) continue
      const score=Math.hypot(dx,dy)+Math.abs(dx*dir[1]-dy*dir[0])*2
      if (score<best) { best=score;next=o }
    }
    if (next) setHover(next)
  })
  byId('zoom-in').addEventListener('click',()=>zoomBy(1.3,{x:camera.w/2,y:camera.h/2}))
  byId('zoom-out').addEventListener('click',()=>zoomBy(1/1.3,{x:camera.w/2,y:camera.h/2}))
  byId('fit').addEventListener('click',resetCamera)

  function readGroups() {
    if (readOnly) return []
    return (view.allowed_actions || []).map(action=>{
      const type=action.action_type
      const choices=action.payload_schema?.properties?.choice?.oneOf || []
      const opts=choices.filter(o=>typeof o.const==='string').map(o=>{
        const at=o['x-at'] || LOC[type]
        const id=Number.isInteger(o['x-id']) ? o['x-id'] : Number(o.const.split(':')[0])
        const pos=AREA[at] && Number.isInteger(id) && place(at,id) ? {at,id} : null
        return {value:o.const,title:o.title || action.label,pos}
      })
      return {type,label:action.label,opts}
    }).filter(g=>g.opts.length)
  }
  function selectGroup(type) {
    if (type!==active) { draftChoice=null; numberedListOpen=false }
    active=type; setHover(null); inspected=null
    scheduler.preempt()
    renderSheet(); mapNote(); queuePaint()
  }
  function submit(type,value) {
    if (!canAct()) return
    scheduler.preempt()
    hover=null; inspected=null; pointKey=null
    session.submit(type,value)
  }

  function optionSelect(group,spatial) {
    const container=elem('div','selection')
    const select=elem('select')
    select.setAttribute('aria-label',group.label+'选项')
    for (const opt of group.opts) {
      const entry=elem('option','',opt.title)
      entry.value=opt.value; select.append(entry)
    }
    if (group.opts.some(o=>o.value===draftChoice)) select.value=draftChoice
    const choose=()=>submit(group.type,select.value)
    select.disabled=!canAct()
    const confirm=button('预填选择','submit',choose)
    confirm.disabled=!canAct()
    select.addEventListener('change',()=>{
      draftChoice=select.value
      if (spatial) setHover(group.opts.find(o=>o.value===draftChoice))
    })
    container.append(select,confirm)
    return container
  }
  function renderChoices() {
    const state=getBoard(), stage=view.phase
    const group=selectedGroup()
    if (!group) {
      sheet.append(elem('h2','',state.winner?'对局结束':readOnly?'只读棋盘':'等待行动'))
      if (state.winner) sheet.append(elem('p','copy',state.winner.summary || state.summary))
      else if (currentMember()) sheet.append(elem('p','copy','当前行动席位：'+currentMember().display_name))
      if (state.special?.summary) sheet.append(elem('p','hint',state.special.summary))
      return
    }
    if (groups.length>1) {
      sheet.append(elem('h2','','选择行动'))
      const tray=elem('div','group-list')
      for (const g of groups) {
        const chip=button(g.label,'',()=>selectGroup(g.type))
        chip.setAttribute('aria-pressed',String(g===group))
        chip.disabled=!canAct(); tray.append(chip)
      }
      sheet.append(tray)
    }
    const heading=elem(groups.length===1?'h2':'h3','',group.label)
    sheet.append(heading)
    const build = ['road','ship','settlement','city'].indexOf(group.type)
    if (stage==='build' && build>=0 && view.private_state?.construction) {
      const {cost,left} = view.private_state.construction
      sheet.append(elem('p','copy','费用 '+resourceList(cost[build])+' · 余 '+left[build]+' 枚 · '+group.opts.length+' 处可建'))
    }
    if (stage==='port_setup' && Number.isInteger(state.next_port)) {
      sheet.append(elem('p','copy','待布置：'+(RES[state.next_port] || '通用')+'港'))
    }
    const own=view.private_state || {}
    const econ=own.economy || own
    if (stage==='discard' && econ.discard_left) sheet.append(elem('p','copy','还需弃置 '+econ.discard_left+' 张。'))
    if (stage==='gold' && econ.gold_left) sheet.append(elem('p','copy','还可领取 '+econ.gold_left+' 张。'))
    if (stage==='plenty' && econ.plenty_left) sheet.append(elem('p','copy','还可领取 '+econ.plenty_left+' 张。'))
    const trade=econ.trade
    if (trade?.give && trade?.want && (stage==='trade_reply' || stage==='trade_draft')) {
      const given=resourceList(trade.give), wanted=resourceList(trade.want)
      const proposer=Number.isInteger(trade.from) ? playerName(trade.from) : '报价者'
      const peer = Number.isInteger(trade.to) ? playerName(trade.to) : '待选交易对象'
      sheet.append(elem('p','copy',proposer+' → '+peer+' · 付出 '+given+'　索取 '+wanted))
      if (Number.isInteger(trade.from) && own.hand) {
        const sign = view.players[trade.from]?.actor_id===view.viewer_id ? -1 : 1
        const net = trade.give.map((v,i)=>sign*(v-trade.want[i]))
        const missing = (sign===1 ? trade.want : trade.give).map((n,i)=>Math.max(0,n-own.hand[i]))
        if (missing.some(Boolean)) {
          sheet.append(elem('p','copy','无法支付，缺 '+resourceList(missing)))
        } else {
          const detail = elem('details')
          detail.append(elem('summary','','查看成交后本席库存'),
            elem('p','copy',resourceList(own.hand.map((n,i)=>n+net[i])) || '无资源'))
          sheet.append(detail)
        }
        sheet.append(elem('p','hint','本席净变化 · '+(net.map((n,i)=>n ? RES[i]+(n>0?'+':'')+n : '').filter(Boolean).join('、') || '无')))
      }
    }
    const spatial=group.opts.every(o=>o.pos)
    if (spatial) {
      const at=group.opts[0].pos.at
      sheet.append(elem('p','hint','在海图点选亮起的'+AREA[at]+'，或按编号选择位置。'))
      const details=elem('details')
      details.open=numberedListOpen
      details.addEventListener('toggle',()=>{ if (details.isConnected) numberedListOpen=details.open })
      details.append(elem('summary','','按编号选择（'+group.opts.length+' 处）'),optionSelect(group,true))
      sheet.append(details)
      return
    }
    if (group.opts.length>12) {
      sheet.append(optionSelect(group,false)); return
    }
    const list=elem('div','option-list')
    for (const opt of group.opts) {
      const b=button(opt.title,'option',()=>submit(group.type,opt.value))
      b.disabled=!canAct()
      b.setAttribute('aria-pressed', String(draftChoice === opt.value))
      list.append(b)
    }
    sheet.append(list)
  }
  function renderSheet() {
    sheet.replaceChildren()
    if (view) renderChoices()
  }
  function renderDice() {
    const dice=byId('dice'), values=getBoard().dice || []
    const valid=values.length===2 && values.every(v=>Number.isInteger(v) && v>=1 && v<=6)
    dice.hidden=!valid
    if (!valid) { dice.replaceChildren(); return }
    const total=values[0]+values[1]
    dice.setAttribute('aria-label','骰子 '+values.join(' 加 ')+'，共 '+total+' 点')
    dice.title=dice.getAttribute('aria-label')
    dice.replaceChildren()
    for (const v of values) {
      const die=elem('span','die')
      for (const n of PIPS[v]) {
        const dot=elem('i','pip')
        dot.style.gridColumn=String(n%3+1); dot.style.gridRow=String(Math.floor(n/3)+1); die.append(dot)
      }
      dice.append(die)
    }
  }
  function renderFrame() {
    const state=getBoard()
    const activePlayer=currentMember()
    const phaseLabel=state.phase_label || PHASE[view.phase] || selectedGroup()?.label || '行动'
    byId('title').textContent=state.title || '卡坦岛'
    const info=['第 '+view.round_num+' 轮',state.special_build?'特别建造':phaseLabel,'目标 '+state.target+' 分']
    if (activePlayer) info.push(activePlayer.display_name)
    if (readOnly) info.push('只读')
    byId('turn').textContent=info.join(' · ')
    byId('log').textContent=state.summary || ''
    byId('map-tools').hidden=!geometry.tiles.length
    canvas.tabIndex=geometry.tiles.length ? 0 : -1
    renderDice(); renderSheet(); dirtyMap(); mapNote()
  }
  const activeAnimations=[]
  function boardAnchor(anchor) {
    if (anchor?.kind!=='custom') return null
    const match=/^(node|edge|tile)[:_](\d+)$/.exec(anchor.id)
    if (!match || !place(match[1],Number(match[2]))) return null
    return {at:match[1],id:Number(match[2])}
  }
  function addBoardEffect(cue,target) {
    const state=getBoard(), {at,id}=target
    const from=boardAnchor(cue.from)
    const move=cue.kind==='move' && from?.at===at && from.id!==id &&
      ((at==='edge' && state.routes[id]?.ship) || (at==='tile' && (state.robber===id || state.pirate===id)))
    if (move) dirty=true
    effects.push({...target,kind:move?'move':'highlight',from:from?.id,
      start:performance.now(),duration:(move?325:410)/speed})
  }
  const scheduler=window.AtpSandboxMotion.createSandboxMotionScheduler({
    root:byId('table'),
    onGroup:({mode,cues})=>{
      clearEffects()
      byId('skip').hidden=mode!=='queue'
      for (const cue of cues) {
        const dest=cue.to
        if (dest?.kind==='custom') {
          const target=boardAnchor(dest)
          if (target) addBoardEffect(cue,target)
          if (dest.id==='dice' && cue.kind==='roll') {
            for (const die of byId('dice').children) {
              if (die.animate) activeAnimations.push(die.animate([
                {transform:'translateY(-2px) rotate(-13deg)'},{transform:'translateY(1px) rotate(8deg)'},{transform:'none'}
              ],{duration:380/speed,easing:'ease-out'}))
            }
          }
        }
      }
      queuePaint()
    },
    onComplete:clearEffects
  })
  function clearEffects() {
    if (effects.some(e=>e.kind==='move')) dirty=true
    effects=[]
    for (const anim of activeAnimations.splice(0)) anim.cancel()
    byId('skip').hidden=true
    queuePaint()
  }
  byId('skip').addEventListener('click',()=>scheduler.skip())
  const session=connect(byId('table'),{
    onView(raw,context) {
      const previous=getBoard()
      const decoded=expandBoard(raw.public_state)
      const next={...raw,public_state:decoded.state}
      const changedLayout=next.room_id!==view?.room_id || next.public_state.scenario!==previous.scenario ||
        next.public_state.tiles?.length!==previous.tiles?.length
      const changedTurn=next.phase_seq!==view?.phase_seq || next.phase!==view?.phase ||
        next.active_speaker_id!==view?.active_speaker_id
      if (context.contextChanged) {
        active=''
        scheduler.resetHistory()
      }
      if (changedLayout) resetCamera()
      if (context.contextChanged || changedLayout || changedTurn) {
        draftChoice=null; numberedListOpen=false; inspected=null; drag=null
      }
      view=next
      readOnly=context.readOnly
      geometry=decoded.geometry
      groups=readGroups()
      if (!groups.some(g=>g.type===active)) {
        active=groups[0]?.type || ''
        draftChoice=null; numberedListOpen=false
      }
      hover=null; pointKey=null
      if (inspected && !place(inspected.at,inspected.id)) inspected=null
      renderFrame()
    },
    onActionState(state) {
      const group = groups.find(g => g.type === state.action_type)
      if (group?.opts.some(o => o.value === state.payload?.choice)) {
        active = group.type
        draftChoice = state.payload.choice
      } else if (!state.action_type) draftChoice = null
      renderSheet(); mapNote(); queuePaint()
    },
    onResize:dirtyMap,
    onPresentation(presentation,nextSpeed) {
      speed=nextSpeed
      scheduler.setSpeed(speed)
      scheduler.schedule(presentation)
    }
  })
  for (let i=0;i<=8;i++) {
    const image=new Image()
    image.onload=dirtyMap
    image.src='tiles/'+i+'.webp'
    textures.push(image)
  }
})()
