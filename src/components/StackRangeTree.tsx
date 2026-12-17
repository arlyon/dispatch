import { createEffect, createMemo, createSignal, For, on, onCleanup, onMount, Show } from 'solid-js';
import { stackSteps } from '../stackProgress';
import type { ReviewStack, ReviewSummary, Source, StackRange } from '../types';

type Interval = {first:number; last:number};

export default function StackRangeTree(props:{
  stack:ReviewStack; reviewed:ReadonlySet<string>; source:Source; reviews:ReviewSummary[]; disabled:boolean;
  onRange:(range:StackRange)=>void;
}) {
  const groups=createMemo(()=>{
    let offset=0;
    return props.stack.members.map(member=>{
      const first=offset;
      offset+=member.commits.length;
      return {member,first,last:offset-1};
    });
  });
  const steps=createMemo(()=>stackSteps(props.stack));
  const selected=createMemo(()=>{
    const first=steps().findIndex(c=>c.base===props.source.base);
    const last=steps().findIndex(c=>c.head===props.source.head);
    return first<0||last<first?undefined:{first,last};
  });
  const state=({first,last}:Interval)=>{
    const span=selected();
    if(!span||span.first>last||span.last<first)return false;
    return span.first<=first&&span.last>=last?true:'mixed';
  };
  const identity=createMemo(()=>JSON.stringify([props.source.repo,groups().map(g=>g.member.source.head)]));
  const [expanded,setExpanded]=createSignal(new Set<string>());
  let anchor:Interval|undefined, expected:string|undefined;
  createEffect(on(identity,()=>{
    anchor=undefined;
    setExpanded(new Set([props.stack.members[props.stack.position].source.headRef]));
  }));
  createEffect(()=>{
    if(expected!==`${props.source.base}:${props.source.head}`)anchor=undefined;
  });
  function select(interval:Interval,extend:boolean){
    if(props.disabled)return;
    if(!extend||!anchor)anchor=extend?(selected()||interval):interval;
    const first=Math.min(anchor.first,interval.first),last=Math.max(anchor.last,interval.last);
    const base=steps()[first].base,{head,member}=steps()[last];
    expected=`${base}:${head}`;
    props.onRange({base,head,branch:member.source.headRef,reviewId:member.source.base===base&&member.source.head===head?member.reviewId:null});
  }
  const allOpen=()=>expanded().size===groups().length;
  function toggle(name:string){
    const next=new Set(expanded());
    if(!next.delete(name))next.add(name);
    setExpanded(next);
  }
  // One clipped background also spans intervening PR headers and wrapped rows.
  let tree!:HTMLDivElement;
  function paint(){
    const rows=tree.querySelectorAll<HTMLElement>('[data-highlight="true"]');
    const first=rows[0],last=rows[rows.length-1];
    tree.style.setProperty('--range-start',`${first?.offsetTop??tree.clientHeight}px`);
    tree.style.setProperty('--range-end',`${last?tree.clientHeight-last.offsetTop-last.offsetHeight:0}px`);
  }
  createEffect(()=>{
    selected();expanded();groups();
    const frame=requestAnimationFrame(paint);
    onCleanup(()=>cancelAnimationFrame(frame));
  });
  onMount(()=>{
    const observer=new ResizeObserver(paint);observer.observe(tree);
    onCleanup(()=>observer.disconnect());
  });
  return <section class="range-tree" aria-label="Revision range">
    <div class="range-bar"><strong>Range</strong><span>{groups().length} branches · {props.reviewed.size}/{steps().length} commits reviewed</span>
      <span class="spacer"/><span>Shift-click to extend</span>
      <button disabled={props.disabled} onClick={()=>select({first:0,last:steps().length-1},false)}>Entire stack</button>
    </div>
    <div ref={tree} class="range-rows">
      <div class="range-row range-base"><i/><span>{groups()[0].member.source.baseRef}</span><code>{steps()[0].base.slice(0,7)}</code><span class="spacer"/>
        <button onClick={()=>setExpanded(new Set(allOpen()?[]:groups().map(g=>g.member.source.headRef)))}>{allOpen()?'Collapse':'Expand'} all</button>
      </div>
      <For each={groups()}>{group=>{
        const {member,first}=group,name=member.source.headRef;
        const open=()=>expanded().has(name);
        const checked=()=>member.commits.filter(c=>props.reviewed.has(c.head)).length;
        const label=name.split('/').pop()||name;
        const title=()=>props.reviews.find(r=>r.id===member.reviewId)?.title||member.commits[member.commits.length-1].subject;
        return <>
          <div class="range-row" data-highlight={state(group)===true||(!open()&&state(group)==='mixed')}>
            <button class="range-toggle" aria-label={`Toggle ${name} commits`} aria-expanded={open()} onClick={()=>toggle(name)}>{open()?'⌄':'›'}</button>
            <button class="range-pick range-branch" title={name} disabled={props.disabled} aria-pressed={state(group)} onClick={event=>select(group,event.shiftKey)}>
              <i/><strong>{member.number?`#${member.number} `:''}{label}</strong>
              <span>{title().startsWith(label)?title().slice(label.length).replace(/^\s*[—:–-]\s*/,''):title()}</span>
              <small classList={{'range-checked':checked()===member.commits.length}}>{checked()===member.commits.length?'✓ ':''}{checked()}/{member.commits.length} reviewed</small>
            </button>
          </div>
          <Show when={open()}><For each={member.commits}>{(commit,index)=>{
            const point={first:first+index(),last:first+index()};
            return <div class="range-row" data-highlight={state(point)===true}>
              <button class="range-pick range-commit" disabled={props.disabled} aria-pressed={state(point)} title={`${commit.head} ${commit.subject}`} onClick={event=>select(point,event.shiftKey)}>
                <i/><code>{commit.head.slice(0,7)}</code><span>{commit.subject}</span><Show when={props.reviewed.has(commit.head)}><small class="range-checked">✓ Reviewed</small></Show>
              </button>
            </div>;
          }}</For></Show>
        </>;
      }}</For>
    </div>
    <div class="range-bar" aria-live="polite"><Show when={selected()} fallback="Custom comparison">{span=>{
      const count=()=>span().last-span().first+1;
      return <strong>{count()} {count()===1?'commit':'commits'} selected</strong>;
    }}</Show><span class="spacer"/>Base <code>{props.source.base.slice(0,7)}</code> → Head <code>{props.source.head.slice(0,7)}</code></div>
  </section>;
}
