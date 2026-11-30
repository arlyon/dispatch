import { Show } from "solid-js";
import type { DiffMode } from "./review-ui";

export default function ChangeContext(props:{prUrl?:string;mode:DiffMode;onMode:(mode:DiffMode)=>void;hasGutter:boolean;onOpenPR:()=>void}) {
  return <div class="diff-toolbar"><div class="segmented" role="group" aria-label="Diff view"><button classList={{active:props.mode==="unified"}} aria-pressed={props.mode==="unified"} onClick={()=>props.onMode("unified")}>Unified</button><button classList={{active:props.mode==="split"}} aria-pressed={props.mode==="split"} onClick={()=>props.onMode("split")}>Split</button></div><span class="spacer"/><Show when={props.prUrl}>{url=><button class="guide-link" aria-label="Open PR" title={`Open ${url()} in your browser`} onClick={props.onOpenPR}>Open PR ↗</button>}</Show><span class="comment-placement">Comments: {props.hasGutter?"beside":"inline"}</span></div>;
}
