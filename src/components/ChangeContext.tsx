import { Show } from "solid-js";
import ChangeDetails, {type Briefing} from './ChangeDetails';
import Icon from "./Icon";
import type { ReviewStack, ReviewSummary, Source, StackRange } from "../types";
import StackRangeTree from "./StackRangeTree";
import type { DiffMode } from "./review-ui";

export default function ChangeContext(props:{source:Source;brief:Briefing;reviewed:ReadonlySet<string>;stack?:ReviewStack;reviews:ReviewSummary[];onRange:(range:StackRange)=>void;rangeDisabled:boolean;title:string;fileCount:number;complete:boolean;mode:DiffMode;onMode:(mode:DiffMode)=>void;hasGutter:boolean;onOpenPR:()=>void}) {
  return <section class="review-summary">
    <div class="review-info-strip">
      <span class="state-pill" classList={{"submitted-state":props.complete}}><Icon name={props.complete?"archive":"branch"}/>{props.complete?"Archived":props.source.prUrl?"Pull request":"Local change"}</span>
      <strong class="change-title" title={props.title}>{props.title}</strong>
      <span class="muted">{props.fileCount} {props.fileCount===1?"file":"files"}</span>
    </div>
    <ChangeDetails source={props.source} brief={props.brief}/>
    <Show when={props.stack} fallback={<section class="always-visible-stack" aria-label="Revision range"><span class="stack-caption">Range</span><div class="stack-graph"><div><i class="stack-node"/><span>{props.source.baseRef}</span><small>Base · {props.source.base.slice(0,7)}</small></div><div class="current"><i class="stack-node"/><span>{props.source.headRef}</span><small>Current change · {props.source.head.slice(0,7)}</small></div></div></section>}>
      {stack=><StackRangeTree reviewed={props.reviewed} stack={stack()} source={props.source} reviews={props.reviews} disabled={props.rangeDisabled} onRange={props.onRange}/>}
    </Show>
    <div class="diff-toolbar"><div class="segmented" role="group" aria-label="Diff view"><button classList={{active:props.mode==="unified"}} aria-pressed={props.mode==="unified"} onClick={()=>props.onMode("unified")}>Unified</button><button classList={{active:props.mode==="split"}} aria-pressed={props.mode==="split"} onClick={()=>props.onMode("split")}>Split</button></div><span class="spacer"/><Show when={props.source.prUrl}>{url=><button class="guide-link" aria-label="Open PR" title={`Open ${url()} in your browser`} onClick={props.onOpenPR}>Open PR ↗</button>}</Show><span class="comment-placement">Comments: {props.hasGutter?"beside":"inline"}</span></div>
  </section>;
}
