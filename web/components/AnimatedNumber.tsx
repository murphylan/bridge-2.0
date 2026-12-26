
'use client';
import {useEffect,useRef,useState} from 'react';
export default function AnimatedNumber({value,format}:{value:number|null|undefined,format?:(n:number)=>string}){
 const prev=useRef<number|null>(null);const [cls,setCls]=useState('');
 useEffect(()=>{
  if(value==null||prev.current==null||prev.current===value){prev.current=value??null;return;}
  setCls(value>prev.current?'bounce-up':'bounce-down');prev.current=value;
  const t=setTimeout(()=>setCls(''),450);return ()=>clearTimeout(t);
 },[value]);
 const text=value==null?'—':(format?format(value):String(value));
 return <span className={'num '+cls}>{text}</span>;
}