import { createEffect, createMemo, createSignal, For, onCleanup, Show } from 'solid-js';
import { invoke } from '@tauri-apps/api/core';
import type { GitHubSource, ReviewRequest, Source } from '../types';
import { categories, issues, summarize, type Breakdown, type ChangeFilter, type Details } from '../changeDetails';
import type { stackProgress } from '../stackProgress';
import { repositoryName } from './review-ui';
import AnimatedDisclosure from './AnimatedDisclosure';
import './change-details.css';

const number=(value:number)=>value.toLocaleString();
export type Briefing={
  stats:Breakdown;details?:Details;loading:boolean;freshness:string;issues:string[];
  filter:ChangeFilter;onFilter:(value:ChangeFilter)=>void;onError:(message:string)=>void;
};
export function createBriefing(shown:()=>ReviewRequest|undefined,branch:()=>string|undefined,
  progress:()=>ReturnType<typeof stackProgress>,read:()=>ReadonlySet<string>,github:()=>GitHubSource|undefined,
  onError:(message:string)=>void){
  const [filter,setFilter]=createSignal<ChangeFilter>('All');
  const [details,setDetails]=createSignal<Details>();
  const [loading,setLoading]=createSignal(false);
  const [local,setLocal]=createSignal('Checking…');
  const cache=new Map<string,Details>();
  const trace=createMemo(()=>Boolean(progress()));
  const range=createMemo(()=>{const s=shown()?.source;return s&&JSON.stringify([s.repo,s.base,s.head]);});
  createEffect(()=>{range();setFilter('All');});
  createEffect(()=>{
    const review=shown(),name=branch(),key=JSON.stringify([range(),trace(),name?'virtual':review?.id]);
    const cached=cache.get(key);
    setDetails(cached);setLoading(Boolean(review&&!cached));
    if(!review||cached)return;
    const {base,head}=review.source;
    let active=true;
    onCleanup(()=>{active=false;});
    void invoke<Details>('change_details',{id:review.id,selection:name?{branch:name,base,head}:null,trace:trace()}).then(result=>{
      if(!active||!result)return;
      if(cache.size>=24)cache.delete(cache.keys().next().value!);
      cache.set(key,result);setDetails(result);
    }).catch(()=>{if(active)setDetails(undefined);}).finally(()=>{if(active)setLoading(false);});
  });
  const localIds=createMemo(()=>{
    const review=shown();if(!review||review.source.prUrl)return '';
    const ids=progress()?.targets.map(t=>t.review.id);
    return ids?.length?ids.join(','):review.id;
  });
  createEffect(()=>{
    const ids=localIds();if(!ids)return;
    let active=true;
    const refresh=async()=>{
      const statuses=await Promise.all(ids.split(',').map(id=>invoke<boolean|null>('review_freshness',{id}).catch(()=>null)));
      if(active)setLocal(statuses.includes(false)?'Branch changed':statuses.every(v=>v===true)?'Up to date':'Not verified');
    };
    setLocal('Checking…');void refresh();
    window.addEventListener('focus',refresh);
    onCleanup(()=>{active=false;window.removeEventListener('focus',refresh);});
  });
  const freshness=()=>{
    const source=shown()?.source;
    if(!source?.prUrl)return progress()?.unowned?'Not verified':local();
    const head=github()?.heads?.find(h=>h.url===source.prUrl);
    return head?.checking?'Checking…':!head?.head||head.error?'Not verified':head.head.toLowerCase()===source.head.toLowerCase()?'Up to date':'Branch changed';
  };
  const keys=createMemo(()=>{
    const review=shown(),plan=progress();if(!review)return [];
    const refs=plan?[...plan.selected.map(c=>c.member.source.headRef),...plan.selected.map(c=>c.subject),...(branch()?[]:[review.title])]:[review.source.headRef,review.title];
    return issues([details()?.linkedIssue||'',...refs]);
  });
  const done=createMemo(()=>progress()?.done||new Set<string>(),new Set<string>(),{equals:(a,b)=>a.size===b.size&&[...a].every(key=>b.has(key))});
  const stats=createMemo(()=>summarize(shown()?.files||[],details(),read(),done()));
  const filtered=createMemo(()=>{
    const review=shown();if(!review||filter()==='All')return review;
    return {...review,files:review.files.filter(file=>stats().matches(file.path,filter()))};
  });
  const brief:Briefing={get stats(){return stats();},get details(){return details();},get loading(){return loading();},get freshness(){return freshness();},get issues(){return keys();},get filter(){return filter();},onFilter:setFilter,onError};
  return {brief,filtered};
}

export default function ChangeDetails(props:{source:Source;brief:Briefing}){
  const stats=()=>props.brief.stats;
  const generated=()=>stats().totals.get('Generated')!;
  const trigger=(key:ChangeFilter)=>({
    'aria-pressed':props.brief.filter===key,
    onClick:()=>props.brief.onFilter(props.brief.filter===key?'All':key),
  });
  const repo=()=>props.source.prUrl?.replace('https://github.com/','').split('/pull/')[0]||repositoryName(props.source.repo);
  const preview=createMemo(()=>`${repo()} · +${number(stats().added)} −${number(stats().removed)} non-generated${generated().files?` · ${generated().files} generated files`:''}${stats().percent!==null?` · ${stats().percent}% reviewed`:''}`);
  const workspace=(issue:string)=>props.brief.details?.workspaces[issue.split('-')[0]];
  async function openIssue(issue:string){
    try{await invoke('open_linear_issue',{issue,workspace:workspace(issue)});}
    catch(error){props.brief.onError(`Cannot open ${issue}: ${String(error)}`);}
  }
  return <>
    <AnimatedDisclosure class="pr-content-card" title="Change details" preview={preview()}>
      <div class="context-body change-details">
        <div class="change-meta">
          <dl>
            <dt>Repository</dt><dd title={props.source.repo}>{repo()}</dd>
            <dt>Base</dt><dd class="revision"><span>{props.source.baseRef===props.source.base?'Commit':props.source.baseRef}</span><code title={props.source.base}>{props.source.base.slice(0,7)}</code></dd>
            <dt>Head</dt><dd class="revision"><span>{props.source.headRef}</span><code title={props.source.head}>{props.source.head.slice(0,7)}</code></dd>
            <dt>Snapshot</dt><dd classList={{'changed-snapshot':props.brief.freshness==='Branch changed'}}>{props.brief.freshness}</dd>
            <Show when={props.brief.issues.length}><dt>Issues</dt><dd class="issue-list"><For each={props.brief.issues}>{issue=>
              <Show when={workspace(issue)} fallback={<span>{issue}</span>}><button title={`Open ${issue} in Linear · ${workspace(issue)}`} onClick={()=>void openIssue(issue)}>{issue} ↗</button></Show>
            }</For></dd></Show>
          </dl>
          <details class="revision-details"><summary>Full revision IDs</summary><dl><dt>Repository</dt><dd>{props.source.repo}</dd><dt>Base</dt><dd class="mono">{props.source.base}</dd><dt>Head</dt><dd class="mono">{props.source.head}</dd></dl></details>
        </div>
        <div class="change-stats" aria-label="Change breakdown">
          <button class="count-row count-total" {...trigger('All')}><strong>Changes</strong><span>{stats().rows.size} files</span><b class="plus">+{number(stats().added+generated().added)}</b><b class="minus">−{number(stats().removed+generated().removed)}</b></button>
          <For each={categories}>{key=>{
            const row=()=>stats().totals.get(key)!;
            return <Show when={row().files}><button class="count-row" {...trigger(key)}><span>{key}</span><span>{row().files}</span><b class="plus">+{number(row().added)}</b><b class="minus">−{number(row().removed)}</b></button></Show>;
          }}</For>
          <div class="progress-title"><strong>Non-generated lines</strong><span>{props.brief.loading?'Calculating…':stats().percent===null?'No changes':`${stats().percent}% reviewed`}</span></div>
          <Show when={stats().lines}>
            <div class="line-progress"><button {...trigger('Reviewed')} aria-label="Filter reviewed lines" style={{width:`${100*stats().reviewed/stats().lines}%`}}/><button {...trigger('Unreviewed')} aria-label="Filter unreviewed lines"/></div>
            <div class="progress-labels"><button {...trigger('Reviewed')}>{number(stats().reviewed)} reviewed</button><button {...trigger('Unreviewed')}>{number(stats().lines-stats().reviewed)} unreviewed</button></div>
          </Show>
          <Show when={stats().shared}><small title="Git aligned repeated text differently. Mark the file or all contributing commits reviewed to count these lines.">{stats().shared} shared {stats().shared===1?'line':'lines'} across commits</small></Show>
          <Show when={stats().unavailable}><small>{stats().unavailable} unavailable files excluded from line counts</small></Show>
          <Show when={!props.brief.loading&&!props.brief.details}><small>Snapshot counts only. Commit attribution unavailable.</small></Show>
        </div>
        <div class="change-signals">
          <Show when={props.brief.details?.commits}>{n=><span>{n()} {n()===1?'commit':'commits'}</span>}</Show>
          <Show when={stats().dependencies}><button {...trigger('Dependencies')}>{stats().dependencies} dependency {stats().dependencies===1?'file':'files'}</button></Show>
          <For each={['Migrations','Generated'] as const}>{key=><Show when={stats().totals.get(key)?.files}>{count=><button {...trigger(key)}>{count()} {key==='Migrations'?(count()===1?'migration':'migrations'):(count()===1?'generated file':'generated files')}</button>}</Show>}</For>
        </div>
      </div>
    </AnimatedDisclosure>
    <Show when={props.brief.filter!=='All'}><div class="active-change-filter"><span>{props.brief.filter} · Save still covers the selected range</span><button onClick={()=>props.brief.onFilter('All')}>Show all ×</button></div></Show>
  </>;
}
