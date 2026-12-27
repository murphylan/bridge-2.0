function mountBridgeFlow(svg,label){
const layer=svg.querySelector('#flows'),ends={gpt:[[144,92],[269,157]],muse:[[556,92],[431,157]],heartbeat:[[350,231],[350,285]]},active=new Set()
function clear(){for(const a of active)a.cancel();active.clear();layer.replaceChildren()}
function pulse(e){
const k=e.kind,h=k==='heartbeat',patrol=k==='patrol_ok'||k==='patrol_fail',pub=k==='published',fetched=k==='fetched',back=['ack','delivered','nudge_delivered'].includes(k),bad=/^(nudge_)?(failed|unknown|parked)$/.test(k)||k==='patrol_fail'
if(!h&&!patrol&&!pub&&!fetched&&!back&&!bad&&!['attempt','nudge_attempt'].includes(k))return
const role=h?'heartbeat':pub?e.source:patrol?(e.target||e.source):e.target
if(!Object.hasOwn(ends,role)||(!h&&role==='heartbeat'))return
let [a,b]=ends[role];if(!h&&!pub&&!back&&!patrol)[a,b]=[b,a]
const color=h?'#ffcf59':bad?'#ff687c':k==='ack'?'#c5a1ff':fetched?'#ffd166':k.startsWith('nudge_')?'#ffae50':back?'#51ffc3':role==='gpt'?'#54c7ff':'#43ffda'
const name=h?'Heartbeat':role==='gpt'?'GPT':'Muse'
label.textContent=h?'心跳触发':name+' · '+(patrol?(bad?'巡检失败':'巡检完成'):pub?'发布':fetched?(e.reasonCode==='redelivery'?'重投取出':'取出'):k==='ack'?(e.reasonCode==='supplement_ack'?'补 ACK':e.reasonCode==='isolation_ack'?'隔离 ACK':e.reasonCode==='reconciled_ack'?'对账 ACK':'通道 ACK'):back?'已送达':bad?'异常':k==='nudge_attempt'?'催办':'发送')
const g=document.createElementNS(svg.namespaceURI,'g')
layer.append(g)
for(const [width,stroke,length] of [[11,color,40],[4,color,30],[2,'white',14]]){
const path=document.createElementNS(svg.namespaceURI,'path')
for(const [key,v] of Object.entries({d:'M'+a+'L'+b,fill:'none',stroke,'stroke-width':width,'stroke-linecap':'round',pathLength:100,'stroke-dasharray':length+' 180'}))path.setAttribute(key,v)
if(width===11)path.setAttribute('filter','url(#halo)')
g.append(path)}
const reduced=matchMedia('(prefers-reduced-motion: reduce)').matches
if(reduced)g.querySelectorAll('path').forEach(p=>p.removeAttribute('stroke-dasharray'))
const anim=g.animate(reduced?[{opacity:1},{opacity:0}]:[{strokeDashoffset:'42',opacity:0},{strokeDashoffset:'15',opacity:1,offset:.2},{strokeDashoffset:'-76',opacity:1,offset:.83},{strokeDashoffset:'-102',opacity:0}],{duration:740,fill:'forwards'})
active.add(anim);anim.onfinish=()=>{g.remove();active.delete(anim)}
}
return {pulse,clear}}

export function connectBridgeFlow(svg,label,store){
  const flow=mountBridgeFlow(svg,label)
  const reset=()=>{flow.clear();label.textContent=store.getState().stale?'数据过期':'等待新事件'}
  reset()
  const unsubscribe=store.subscribe((state,prev)=>{
    if(document.hidden||state.stale||!state.snapshot||state.epochReset!==prev.epochReset){
      reset()
      if(state.stale)label.textContent='数据过期'
      return
    }
    if(state.pulses===prev.pulses)return
    for(const e of state.pulses){
      if(e.kind==='heartbeat' && (state.snapshot.heartbeat?.state!=='fresh'||!state.snapshot.heartbeat.value?.running))continue
      flow.pulse(e)
    }
  })
  document.addEventListener('visibilitychange',reset)
  return ()=>{unsubscribe();document.removeEventListener('visibilitychange',reset);flow.clear()}
}
