// One bounded macOS worker per operation. Read AX text directly without scrolling or focus changes.
#include <unistd.h>
#include <stdio.h>
#include <signal.h>
#include <stdlib.h>
#import <Cocoa/Cocoa.h>
#import <ApplicationServices/ApplicationServices.h>
#define AX(v) ((__bridge AXUIElementRef)(v))
static id attr(id e, NSString *key) {
    CFTypeRef value=NULL;
    if (!e || AXUIElementCopyAttributeValue(AX(e),(__bridge CFStringRef)key,&value)) return nil;
    return CFBridgingRelease(value);
}
// Shared application selector: the reader and Rust sender must target the
// same explicitly configured bundle. Never fall back to another running app.
static NSString *configuredBundle(void) {
    NSString *bundle=NSProcessInfo.processInfo.environment[@"BRIDGE_GPT_BUNDLE_ID"];
    return bundle.length?bundle:@"com.openai.chat";
}
static id window(id app) {
    NSArray *wins=attr(app,@"AXWindows");
    if(wins.count==1) return wins.firstObject;
    id w=attr(app,@"AXFocusedWindow");
    if(w && [wins containsObject:w]) return w;
    return nil;
}
static NSMutableArray *turns;
static id editor, sendButton;
static NSString *sessionTitle;
static int regions, editors, sends;
static NSUInteger cleanedRows, cleanedParts;
static BOOL busy, broken;
// exit12 diagnostic counters: structural only, no AX text.
static int stopButtons, stopInside, stopOutside, stopEnabled, stopDepth;
static NSString *stopKind; // one of the fixed busy labels below
static int brokenCount, brokenRoleCount, brokenDepthCount;
static int firstBrokenDepth, maxDepth;

static void walk(id e, BOOL inside, int depth) {
    if(depth>maxDepth)maxDepth=depth;
    if(depth>120){
        broken=YES;brokenCount++;brokenDepthCount++;
        if(firstBrokenDepth<0)firstBrokenDepth=depth;
        return;
    }
    NSString *role=attr(e,@"AXRole");
    if(!role){
        broken=YES;brokenCount++;brokenRoleCount++;
        if(firstBrokenDepth<0)firstBrokenDepth=depth;
        return;
    }
    NSString *label=attr(e,@"AXTitle");
    if([role isEqual:@"AXButton"] && !label.length) label=attr(e,@"AXDescription");
    if([role isEqual:@"AXWebArea"] && label.length)sessionTitle=label;
    if([label isEqual:@"Conversation"] && [attr(e,@"AXSubrole") isEqual:@"AXLandmarkRegion"]){
        regions++;inside=YES;
    }
    if(inside && [role isEqual:@"AXHeading"]){
        NSString *who=[label isEqual:@"ChatGPT said:"]?@"assistant":([label isEqual:@"You said:"]?@"user":nil);
        if(who) {
            [turns addObject:[@{@"role":who,@"parts":[NSMutableArray array]} mutableCopy]];
            return; // Do not include the speaker heading in the message.
        }
    }
    if([role isEqual:@"AXTextArea"]){
        if([label isEqual:@"Ask ChatGPT"]||[label isEqual:@"Work with ChatGPT"]){editor=e;editors++;}
        return;
    }
    if([role isEqual:@"AXButton"]){
        if(label && [@[@"Stop",@"Stop generating",@"Stop streaming"] containsObject:label]){
            stopButtons++;
            if(inside)stopInside++;else stopOutside++;
            if(!stopKind){stopKind=label;stopDepth=depth;}
            id enabled=attr(e,@"AXEnabled");
            if([enabled isKindOfClass:NSNumber.class] && [enabled boolValue]){stopEnabled++; if(inside)busy=YES;}
            else if(inside && ![enabled isKindOfClass:NSNumber.class])busy=YES;
        }
        if([label isEqual:@"Send"]){sendButton=e;sends++;}
        return;
    }
    if(inside && turns.count && [role isEqual:@"AXStaticText"]){
        NSMutableDictionary *turn=turns.lastObject;
        id value=attr(e,@"AXValue");
        if(![value isKindOfClass:NSString.class]) turn[@"invalid"]=@YES;
        else if([value length]) [turn[@"parts"] addObject:value];
        return;
    }
    for(id child in attr(e,@"AXChildren")) walk(child,inside,depth+1);
}
// --- exit12 diagnostic (desensitized, structural only) ---
// Reset every scan global before each walk so counters from a
// previous scan (probe second walk / library reuse) never leak
// into the next diagnostic or gate decision.
static void resetScan(void){
    turns=[NSMutableArray array];regions=editors=sends=0;
    editor=sendButton=nil;sessionTitle=nil;broken=busy=NO;
    stopButtons=stopInside=stopOutside=stopEnabled=0;
    stopKind=nil;stopDepth=-1;
    brokenCount=brokenRoleCount=brokenDepthCount=0;
    firstBrokenDepth=-1;maxDepth=0;
}
// One JSON line to stderr, then the caller returns 12 unchanged.
// busyGates=NO for the library scan: busy alone never triggers
// its exit12, so busy must not be reported as a reason there.
static void exit12Diagnostic(NSString *site, id win, BOOL busyGates){
    NSMutableArray *reasons=[NSMutableArray array];
    if(broken)[reasons addObject:@"broken"];
    if(busyGates && busy)[reasons addObject:@"busy"];
    if(regions!=1)[reasons addObject:@"regions_ne_1"];
    if(!turns.count)[reasons addObject:@"turns_empty"];
    id min=win?attr(win,@"AXMinimized"):nil;
    BOOL minKnown=[min isKindOfClass:NSNumber.class] &&
        CFGetTypeID((__bridge CFTypeRef)min)==CFBooleanGetTypeID();
    NSDictionary *diag=@{
        @"exit_code":@12,@"site":site,
        @"ts_ms":@((long long)(NSDate.date.timeIntervalSince1970*1000)),
        @"busy":@(busy),@"broken":@(broken),@"regions":@(regions),
        @"turns":@(turns.count),@"editors":@(editors),@"sends":@(sends),
        @"minimized":minKnown?@([min boolValue]):NSNull.null,
        @"reason":reasons.firstObject?:@"none",@"reasons":reasons,
        @"stop_buttons":@(stopButtons),
        @"stop_kind":stopKind?:NSNull.null,
        @"stop_inside_region":@(stopInside),
        @"stop_outside_region":@(stopOutside),
        @"stop_enabled":@(stopEnabled),@"stop_depth":@(stopDepth),
        @"broken_count":@(brokenCount),
        @"broken_missing_role":@(brokenRoleCount),
        @"broken_depth_exceeded":@(brokenDepthCount),
        @"first_broken_depth":@(firstBrokenDepth),
        @"max_depth":@(maxDepth)};
    NSData *json=[NSJSONSerialization dataWithJSONObject:diag options:0 error:NULL];
    if(json){
        fprintf(stderr,"ax_exit12 ");
        fwrite(json.bytes,1,json.length,stderr);
        fputc('\n',stderr);
        fflush(stderr);
    }
}
// Port the Python adapter's AX-node cleanup, not a global string replace.
// Preserve literal text within V3 bodies and do not trim real message text.
static BOOL pythonWhitespace(unichar c);
static NSString *strip(NSString *s) {
    NSUInteger lo=0, hi=s.length;
    while(lo<hi && pythonWhitespace([s characterAtIndex:lo]))lo++;
    while(hi>lo && pythonWhitespace([s characterAtIndex:hi-1]))hi--;
    return [s substringWithRange:NSMakeRange(lo,hi-lo)];
}
static NSArray *lines(NSString *s) {
    return [s componentsSeparatedByCharactersInSet:[NSCharacterSet newlineCharacterSet]];
}
static NSString *beginTarget(NSString *s) {
    if([s isEqual:@"BRIDGE-BEGIN-MUSE"])return @"MUSE";
    if([s isEqual:@"BRIDGE-BEGIN-GPT"])return @"GPT";
    return nil;
}
static BOOL reservedMarker(NSString *s) {
    return [s hasPrefix:@"BRIDGE-BEGIN-"] || [s hasPrefix:@"BRIDGE-END-"];
}
static NSUInteger fenceLength(NSString *s) {
    if(![s hasPrefix:@"```"] && ![s hasPrefix:@"~~~"])return 0;
    unichar c=[s characterAtIndex:0];
    NSUInteger n=0;
    while(n<s.length && [s characterAtIndex:n]==c)n++;
    return n;
}
static BOOL closesFence(NSString *s, unichar c, NSUInteger n) {
    if(s.length<n)return NO;
    for(NSUInteger i=0;i<s.length;i++)if([s characterAtIndex:i]!=c)return NO;
    return YES;
}
// Same strict-outer recognition as Python clean_message_parts(): only complete
// known V3 frames can justify removing Worked for ... / High at the edges.
static BOOL strictFrames(NSString *text) {
    NSString *target=nil;
    NSUInteger n=0, fence=0;
    unichar fenceChar=0;
    BOOL body=NO;
    for(NSString *raw in lines(text)){
        NSString *t=strip(raw);
        if(!target){
            if(!t.length)continue;
            target=beginTarget(t);
            if(!target)return NO;
            body=NO;
        }else if(fence){
            if(t.length)body=YES;
            if(closesFence(t,fenceChar,fence))fence=0;
        }else if(fenceLength(t)){
            fence=fenceLength(t);fenceChar=[t characterAtIndex:0];body=YES;
        }else if(reservedMarker(t)){
            if(!body || ![t isEqual:[@"BRIDGE-END-" stringByAppendingString:target]])return NO;
            target=nil;n++;
        }else if(t.length)body=YES;
    }
    return n>0 && !target && !fence;
}
static BOOL uiNoise(NSString *s) {
    return [@[@"ChatGPT can make mistakes. Check important info.",@"Latest response",@"Skip to content"]
            containsObject:s];
}
static BOOL workedFor(NSString *s) {
    return [s rangeOfString:@"^Worked for ([0-9]+m( [0-9]+s)?|[0-9]+s)$"
                    options:NSRegularExpressionSearch].location!=NSNotFound;
}
static NSString *cleanMessageParts(NSString *role, NSArray *parts, NSUInteger *removed) {
    NSMutableArray *clean=[NSMutableArray array];
    BOOL assistant=[role isEqual:@"assistant"];
    NSString *target=nil;
    NSUInteger fence=0;
    unichar fenceChar=0;
    NSUInteger dropped=0;
    for(NSString *part in parts){
        NSString *t=strip(part);
        // Unlike global text replacement, retain standalone strings and
        // whitespace that occur inside a protocol frame or code example.
        // Retain user text: it is needed for exact delivery echo.
        if(!target && !fence && assistant && (!t.length || uiNoise(t))){
            dropped++;continue;
        }
        if(!assistant && !t.length){dropped++;continue;}
        [clean addObject:part];
        for(NSString *raw in lines(part)){
            NSString *l=strip(raw);
            if(fence){
                if(closesFence(l,fenceChar,fence))fence=0;
            }else if(fenceLength(l)){
                fence=fenceLength(l);fenceChar=[l characterAtIndex:0];
            }else if(!target){
                target=beginTarget(l);
            }else if([l isEqual:[@"BRIDGE-END-" stringByAppendingString:target]]){
                target=nil;
            }
        }
    }
    if(assistant && clean.count>1){
        NSUInteger start=workedFor(strip(clean.firstObject))?1:0;
        NSUInteger stop=clean.count-([strip(clean.lastObject) isEqual:@"High"]?1:0);
        if(start<stop && (start || stop<clean.count)){
            NSArray *candidate=[clean subarrayWithRange:NSMakeRange(start,stop-start)];
            NSString *joined=[candidate componentsJoinedByString:@"\n"];
            if(strictFrames(joined)){
                dropped+=start+clean.count-stop;
                if(removed)*removed=dropped;
                return joined;
            }
        }
    }
    if(removed)*removed=dropped;
    return [clean componentsJoinedByString:@"\n"];
}
static int readSelfTest(void){
    NSString *frame=@"BRIDGE-BEGIN-MUSE\nactual body\nBRIDGE-END-MUSE";
    NSUInteger n=0;
    if(![cleanMessageParts(@"assistant",@[frame],&n) isEqual:frame] || n!=0)return 1;
    if(![cleanMessageParts(@"assistant",@[@"Worked for 1m 2s",frame,@"High",@"Latest response"],&n)
            isEqual:frame] || n!=3)return 2;
    if(![cleanMessageParts(@"assistant",@[@"Worked for 9s",frame,@"High"],&n) isEqual:frame] || n!=2)return 3;
    if(![cleanMessageParts(@"assistant",@[@"Worked for 9s",@"normal prose",@"High"],&n)
            isEqual:@"Worked for 9s\nnormal prose\nHigh"] || n!=0)return 4;
    if(![cleanMessageParts(@"assistant",@[@"BRIDGE-BEGIN-MUSE",@"Latest response",@"High",@"",@"BRIDGE-END-MUSE"],&n)
            isEqual:@"BRIDGE-BEGIN-MUSE\nLatest response\nHigh\n\nBRIDGE-END-MUSE"] || n!=0)return 5;
    if(![cleanMessageParts(@"assistant",@[@"Worked for 9s",@"BRIDGE-BEGIN-MUSE",@"incomplete",@"High"],&n)
            isEqual:@"Worked for 9s\nBRIDGE-BEGIN-MUSE\nincomplete\nHigh"] || n!=0)return 6;
    if(![cleanMessageParts(@"user",@[@"Latest response"],&n) isEqual:@"Latest response"] || n!=0)return 7;
    if(![cleanMessageParts(@"assistant",@[@"Worked for 9s",@"BRIDGE-BEGIN-GPT",@"ACK",@"BRIDGE-END-GPT",@"High"],&n)
            isEqual:@"BRIDGE-BEGIN-GPT\nACK\nBRIDGE-END-GPT"] || n!=2)return 8;
    if(![cleanMessageParts(@"assistant",@[@"Worked for 9s",@"BRIDGE-BEGIN-MUSE",@"x",@"BRIDGE-END-GPT",@"High"],&n)
            isEqual:@"Worked for 9s\nBRIDGE-BEGIN-MUSE\nx\nBRIDGE-END-GPT\nHigh"] || n!=0)return 9;
    puts("ax_read_cleanup_self_test=PASS");
    return 0;
}
static NSArray *collectRows(NSUInteger limit, BOOL allowPartial){
    NSMutableArray *rows=[NSMutableArray array];
    cleanedRows=cleanedParts=0;
    for(NSDictionary *turn in turns.reverseObjectEnumerator){
        if(limit && rows.count==limit)break;
        NSUInteger removed=0;
        NSString *text=cleanMessageParts(turn[@"role"],turn[@"parts"],&removed);
        if(removed){cleanedRows++;cleanedParts+=removed;}
        if(turn[@"invalid"] || ![text stringByTrimmingCharactersInSet:
              NSCharacterSet.whitespaceAndNewlineCharacterSet].length) {
            // During generation an unfinished assistant is not needed to
            // confirm a user echo. Never discard an unreadable user turn.
            if(allowPartial && [turn[@"role"] isEqual:@"assistant"])continue;
            return nil;
        }
        [rows insertObject:@{@"role":turn[@"role"],@"text":text} atIndex:0];
    }
    return rows;
}
static NSArray *collect(void){return collectRows(5,NO);}
// 0115 A supplement: reconcile-only rows. Complete user rows are
// mandatory; only a generating trailing assistant may be omitted.
// No middle row is ever skipped.
static NSArray *collectReconcile(void){
    NSMutableArray *rows=[NSMutableArray array];
    cleanedRows=cleanedParts=0;
    for(NSUInteger i=0;i<turns.count;i++){
        NSDictionary *turn=turns[i];
        NSUInteger removed=0;
        NSString *text=cleanMessageParts(turn[@"role"],turn[@"parts"],&removed);
        if(removed){cleanedRows++;cleanedParts+=removed;}
        BOOL invalid=turn[@"invalid"] || ![text stringByTrimmingCharactersInSet:
              NSCharacterSet.whitespaceAndNewlineCharacterSet].length;
        if(invalid){
            if(busy && i==turns.count-1 &&
               [turn[@"role"] isEqual:@"assistant"])continue;
            return nil;
        }
        if(busy && i==turns.count-1 &&
           [turn[@"role"] isEqual:@"assistant"])continue;
        [rows addObject:@{@"role":turn[@"role"],@"text":text}];
    }
    BOOL hasUser=NO;
    for(NSDictionary *r in rows) if([r[@"role"] isEqual:@"user"])hasUser=YES;
    return hasUser?rows:nil;
}
// Match the proven Python ChatGPTAdapter draft.strip() policy.
// The Unicode whitespace set is Python str.isspace(): do not treat zero-width
// characters, placeholder text, or unreadable values as an empty composer.
static BOOL pythonWhitespace(unichar c) {
    return (c>=0x09 && c<=0x0D) || (c>=0x1C && c<=0x20) ||
        c==0x85 || c==0xA0 || c==0x1680 || (c>=0x2000 && c<=0x200A) ||
        c==0x2028 || c==0x2029 || c==0x202F || c==0x205F || c==0x3000;
}
static BOOL composerEmpty(id value) {
    if(![value isKindOfClass:NSString.class]) return NO;
    for(NSUInteger i=0;i<[value length];i++)
        if(!pythonWhitespace([value characterAtIndex:i]))return NO;
    return YES;
}
static int editorSelfTest(void) {
    for(id value in @[@"", @" ", @"\n", @"\r\t ", @"\u00a0", @"\u3000",
                      [NSString stringWithFormat:@"%C",(unichar)0x1C]])
        if(!composerEmpty(value))return 1;
    for(id value in @[@"Ask ChatGPT", @"test", @" \n draft ", @"\u200b",
                      @"\ufeff", @1, NSNull.null])
        if(composerEmpty(value))return 1;
    if(composerEmpty(nil))return 1;
    puts("editor_guard_self_test=PASS");
    return 0;
}
// No message or editor text crosses this diagnostic boundary.
static int guard(NSArray *before, NSArray *rows, BOOL probe) {
    BOOL matches=before.count>0 && before.count<=rows.count &&
        [[rows subarrayWithRange:NSMakeRange(rows.count-before.count,before.count)] isEqual:before];
    id value=editors==1 ? attr(editor,@"AXValue") : nil;
    BOOL readable=[value isKindOfClass:NSString.class];
    BOOL rawEmpty=readable && [value length]==0;
    BOOL empty=composerEmpty(value);
    int code=editors!=1 ? 30 : !before.count ? 31 : !matches ? 32 :
             !readable ? 33 : !empty ? 34 : 0;
    if(probe || code){
        NSMutableDictionary *stats=[@{@"editors":@(editors),@"before_count":@(before.count),
            @"rows_count":@(rows.count),@"history_match":@(matches),
            @"value_readable":@(readable),@"value_empty":readable ? @(empty) : [NSNull null],
            @"raw_value_empty":readable ? @(rawEmpty) : [NSNull null],
            @"value_whitespace_only":readable ? @(!rawEmpty && empty) : [NSNull null],
            @"cleaned_rows":@(cleanedRows),@"cleaned_parts":@(cleanedParts),
            @"exit_code":@(code)} mutableCopy];
        // Probe only. Return comparison results, never value or placeholder text.
        if(probe && editors==1){
            id placeholder=attr(editor,@"AXPlaceholderValue");
            id count=attr(editor,@"AXNumberOfCharacters");
            BOOL hasPlaceholder=[placeholder isKindOfClass:NSString.class];
            BOOL hasCount=[count isKindOfClass:NSNumber.class] &&
                CFGetTypeID((__bridge CFTypeRef)count)!=CFBooleanGetTypeID() &&
                [count integerValue]>=0;
            NSString *sample=NSProcessInfo.processInfo.environment[@"BRIDGE_AX_PROBE_SAMPLE"];
            stats[@"value_is_ask"]=readable ? @([value isEqual:@"Ask ChatGPT"]) : [NSNull null];
            stats[@"placeholder_readable"]=@(hasPlaceholder);
            stats[@"placeholder_is_ask"]=hasPlaceholder ? @([placeholder isEqual:@"Ask ChatGPT"]) : [NSNull null];
            stats[@"value_is_placeholder"]=readable && hasPlaceholder ?
                @([value isEqual:placeholder]) : [NSNull null];
            stats[@"character_count_available"]=@(hasCount);
            stats[@"character_count"]=hasCount ? count : [NSNull null];
            stats[@"value_is_sample"]=readable && sample.length ?
                @([value isEqual:sample]) : [NSNull null];
            // Diagnostics only. Classify a single whitespace character, never
            // export any non-whitespace draft content or raw code points.
            NSString *kind=@"not_single_whitespace";
            if(readable && [value length]==1){
                unichar c=[value characterAtIndex:0];
                if(c=='\n')kind=@"lf";
                else if(c=='\r')kind=@"cr";
                else if(c==' ')kind=@"space";
                else if(c=='\t')kind=@"tab";
                else if(pythonWhitespace(c))
                    kind=@"other_whitespace";
            }
            id enabled=sends==1 ? attr(sendButton,@"AXEnabled") : nil;
            stats[@"single_whitespace_kind"]=readable ? kind : [NSNull null];
            stats[@"value_utf16_length"]=readable ? @([value length]) : [NSNull null];
            stats[@"send_button_count"]=@(sends);
            stats[@"send_enabled"]=[enabled isKindOfClass:NSNumber.class] ?
                @([enabled boolValue]) : [NSNull null];
        }
        NSData *json=[NSJSONSerialization dataWithJSONObject:stats options:0 error:NULL];
        [NSFileHandle.fileHandleWithStandardOutput writeData:json];
    }
    return code;
}

// 0115 force-restore (2026-12-30, Murphy approved): minimized ChatGPT
// serves stale AX (draft empty/sends=0, minimized flag may lie).
// Record state -> force unminimize+raise+activate (ignore flag) ->
// refresh (observer+runloop+reacquire) -> caller rescans/judges draft.
// Restore original window+focus on EVERY outcome via bridge_ax_restore_state.
static AXObserverRef gObs; static int gNotes;
static void onNotify(AXObserverRef o,AXUIElementRef e,CFStringRef n,void *c){gNotes++;}
// Async-signal safety (PR91 re-review): the handler ONLY records
// the first signal in a sig_atomic_t. No AX/Cocoa/logging/_exit in
// signal context. Normal-context code polls bridge_ax_signal_exit()
// (pump, force_restore steps, Rust sender loops) and then runs the
// ONE unified restore entry (bridge_ax_restore_state / rollback)
// before exiting 128+sig. SIGKILL remains uncatchable; parent
// terminate_worker TERMs with grace first, KILL only last resort.
static volatile sig_atomic_t gSignalExit;
static void flagSignalExit(int sig){ if(!gSignalExit)gSignalExit=sig; }
int bridge_ax_signal_exit(void){ return (int)gSignalExit; }
static void pump(double sec){NSDate *end=[NSDate dateWithTimeIntervalSinceNow:sec];
 while(end.timeIntervalSinceNow>0&&!gSignalExit){CFRunLoopRunInMode(kCFRunLoopDefaultMode,0.05,false);usleep(50000);}}
// refuse reasons (FR3 subdivision): 0 ok 1 busy 2 draft_other 3 draft_unreadable
// 4 editors_ne_1 5 sends_ne_1 6 send_disabled 7 window_lost 8 session_mismatch
int bridge_ax_refuse_reason(int editors,int sends,int busy,int draftKind,int sendEnabled){
 if(editors!=1)return 4; if(busy)return 1; if(draftKind==2)return 3;
 if(draftKind==1)return 2; if(sends!=1)return 5; if(!sendEnabled)return 6; return 0;}
static int refuseSelfTest(void){
 if(bridge_ax_refuse_reason(1,1,0,0,1)!=0)return 1;
 if(bridge_ax_refuse_reason(1,1,1,0,1)!=1)return 2;
 if(bridge_ax_refuse_reason(1,1,0,1,1)!=2)return 3;
 if(bridge_ax_refuse_reason(0,0,0,0,0)!=4)return 4;
 puts("force_refuse_self_test=PASS"); return 0;}

#ifdef BRIDGE_AX_LIBRARY
// Scan-only FFI used by the Rust ChatGPTAdapter. A snapshot retains the
// exact window and elements until Rust drops it. No sending logic or
// AXValue write/AXPress exists in this library.
void *bridge_ax_scan(int *status){
    @autoreleasepool {
        *status=10;
        if(!AXIsProcessTrusted())return NULL;
        NSArray *apps=[NSRunningApplication runningApplicationsWithBundleIdentifier:configuredBundle()];
        *status=apps.count==0?18:19;
        if(apps.count!=1)return NULL;
        NSRunningApplication *chat=apps.firstObject;
        id app=CFBridgingRelease(AXUIElementCreateApplication(chat.processIdentifier));
        AXUIElementSetMessagingTimeout(AX(app),0.6);
        AXUIElementSetAttributeValue(AX(app),CFSTR("AXEnhancedUserInterface"),kCFBooleanTrue);
        id win=window(app);
        *status=11;
        if(!win)return NULL;
        resetScan();
        walk(win,NO,0);
        *status=12;
        if(broken || regions!=1 || !turns.count){
            exit12Diagnostic(@"library_scan",win,NO);
            return NULL;
        }
        NSArray *rows=collectRows(0,busy);
        *status=13;
        if(!rows.count)return NULL;
        *status=23;
        if(![win isEqual:window(app)])return NULL;
        id draft=editors==1?attr(editor,@"AXValue"):nil;
        // 0115 press diagnostics: identity of the unique send
        // button in THIS snapshot (label + enabled only).
        id sendLabel=nil, sendEnabled=nil;
        if(sends==1 && sendButton){
            sendLabel=attr(sendButton,@"AXTitle");
            if(![sendLabel isKindOfClass:NSString.class] || ![sendLabel length])
                sendLabel=attr(sendButton,@"AXDescription");
            sendEnabled=attr(sendButton,@"AXEnabled");
        }
        NSDictionary *data=@{@"session":sessionTitle?:@"", @"busy":@(busy),
            @"editors":@(editors), @"sends":@(sends), @"rows":rows,
            @"send_label":[sendLabel isKindOfClass:NSString.class]?sendLabel:NSNull.null,
            @"send_enabled":[sendEnabled isKindOfClass:NSNumber.class]?@([sendEnabled boolValue]):NSNull.null,
            @"draft":[draft isKindOfClass:NSString.class]?draft:NSNull.null, @"draft_state":[draft isKindOfClass:NSString.class]?([draft length]?@"nonempty":@"empty"):@"unreadable"};
        NSData *json=[NSJSONSerialization dataWithJSONObject:data options:0 error:NULL];
        if(!json){*status=13;return NULL;}
        NSDictionary *snapshot=@{@"app":app,@"window":win,@"pid":@(chat.processIdentifier),
            @"editor":editor?:NSNull.null,@"send":sendButton?:NSNull.null,@"json":json};
        *status=0;
        return (__bridge_retained void *)snapshot;
    }
}
const void *bridge_ax_snapshot_json(void *handle, size_t *length){
    NSDictionary *s=(__bridge NSDictionary *)handle;
    NSData *data=s[@"json"];
    *length=data.length;
    return data.bytes;
}
void *bridge_ax_snapshot_element(void *handle,int which){
    NSDictionary *s=(__bridge NSDictionary *)handle;
    // which: 0=editor, 1=send button, 2=snapshot target window
    // (0115: sender reads AXMinimized from this exact window only).
    id el=which==0?s[@"editor"]:which==1?s[@"send"]:which==2?s[@"window"]:nil;
    return (!el || el==NSNull.null)?NULL:(__bridge void *)el;
}
int bridge_ax_same_window(void *first,void *second){
    NSDictionary *a=(__bridge NSDictionary *)first,*b=(__bridge NSDictionary *)second;
    return [a[@"pid"] isEqual:b[@"pid"]] && [a[@"window"] isEqual:b[@"window"]];
}
int bridge_ax_current_window(void *handle){
    @autoreleasepool {
        NSDictionary *s=(__bridge NSDictionary *)handle;
        return [s[@"window"] isEqual:window(s[@"app"])];
    }
}

// Tri-state window facts: 1=true, 0=false, -1=unknown. Unknown is
// never folded to false (0115 M11-M15: AXMinimized readback said
// minimized, Sender recorded was_minimized=0/was_visible=1 and
// restore never re-minimized). Visibility is bound to the ORIGINAL
// window by matching its AX bounds against CG on-screen bounds;
// other same-pid windows (permission panels, menu bar) never count.
static const char *triName(int v){return v>0?"true":v==0?"false":"unknown";}
static int minimizedTri(id win){
 id min=win?attr(win,@"AXMinimized"):nil;
 if(![min isKindOfClass:NSNumber.class] ||
    CFGetTypeID((__bridge CFTypeRef)min)!=CFBooleanGetTypeID())return -1;
 return [min boolValue]?1:0;
}
static BOOL axWindowBounds(id win,CGRect *out){
 id pos=attr(win,@"AXPosition"),size=attr(win,@"AXSize");
 if(!pos||!size)return NO;
 if(AXValueGetType((__bridge AXValueRef)pos)!=kAXValueCGPointType)return NO;
 if(AXValueGetType((__bridge AXValueRef)size)!=kAXValueCGSizeType)return NO;
 CGPoint pt;CGSize sz;
 if(!AXValueGetValue((__bridge AXValueRef)pos,kAXValueCGPointType,&pt))return NO;
 if(!AXValueGetValue((__bridge AXValueRef)size,kAXValueCGSizeType,&sz))return NO;
 *out=CGRectMake(pt.x,pt.y,sz.width,sz.height);
 return YES;
}
// 1 = origWin itself on screen (unique bounds match), 0 = no match
// (minimized/occluded/other space), -1 = cannot tell (no AX bounds
// or ambiguous duplicate bounds). *candidates counts same-pid
// layer-0 on-screen windows for diagnostics only.
static int boundWindowOnScreen(id win,pid_t pid,int *candidates){
 *candidates=0;
 CGRect axb;
 if(!axWindowBounds(win,&axb))return -1;
 CFArrayRef list=CGWindowListCopyWindowInfo(
  kCGWindowListOptionOnScreenOnly|kCGWindowListExcludeDesktopElements,
  kCGNullWindowID);
 int matches=0;
 for(NSDictionary *w in (__bridge NSArray *)list){
  if([w[(id)kCGWindowOwnerPID] intValue]!=pid)continue;
  if([w[(id)kCGWindowLayer] intValue]!=0)continue;
  (*candidates)++;
  NSDictionary *b=w[(id)kCGWindowBounds];
  if(fabs([b[@"X"] doubleValue]-axb.origin.x)<=2 &&
     fabs([b[@"Y"] doubleValue]-axb.origin.y)<=2 &&
     fabs([b[@"Width"] doubleValue]-axb.size.width)<=2 &&
     fabs([b[@"Height"] doubleValue]-axb.size.height)<=2)matches++;
 }
 if(list)CFRelease(list);
 return matches==1?1:matches==0?0:-1;
}
// Re-minimize decision (GPT freeze 2026-12-30): restore minimized
// ONLY on pre-submit evidence the original window was minimized:
// wasMin==1 (AXMinimized true), or wasVisible==0 (bound origWin
// proven off-screen; covers the flag-lying minimized case, and
// occluded/other-space as before). Unknown alone never minimizes:
// wasMin unknown + wasVisible==1 is a normally-displayed window and
// stays visible; both unknown has no minimized evidence and stays
// visible (the round then fails its evidence check honestly rather
// than disturbing the user); wasMin==0 + wasVisible unknown also
// stays. force is explicit caller-asserted minimized evidence
// (Rust caller currently always passes 0).
static BOOL shouldReminimize(int wasMin,int wasVisible,int force){
 return force||wasMin==1||wasVisible==0;
}
// Signal flag is installed BEFORE first mutation (below) so a
// SIGTERM/SIGINT during the 1.5s pump is recorded; pump aborts
// early and force_restore rolls back in normal context, then the
// Rust caller exits 128+sig. No armed-state duplicate mechanism:
// Rollback a partially-applied force-restore: re-minimize the ORIGINAL
// window iff it was minimized/not visible, refocus original app only
// if ChatGPT is still frontmost (never steal from a third app).
static void rollbackRestore(id win,int wasMin,int wasVisible,pid_t chatPid,pid_t frontPid,const char *why){
 int attempted=shouldReminimize(wasMin,wasVisible,0)?1:0;
 int rc=0;
 if(attempted)
  rc=AXUIElementSetAttributeValue(AX(win),kAXMinimizedAttribute,kCFBooleanTrue);
 NSRunningApplication *now=NSWorkspace.sharedWorkspace.frontmostApplication;
 if(frontPid && now.processIdentifier==chatPid && frontPid!=chatPid){
  NSRunningApplication *front=[NSRunningApplication runningApplicationWithProcessIdentifier:frontPid];
  if(front)[front activateWithOptions:0];
 }
 int postMin=attempted?minimizedTri(win):-1;
 int cand=0;int postOn=attempted?boundWindowOnScreen(win,chatPid,&cand):-1;
 fprintf(stderr,"sender force_restore_rollback why=%s attempted=%d reminimize_rc=%d post_minimized=%s post_onscreen=%s\n",
  why,attempted,rc,triName(postMin),triName(postOn));
}
// Returns retained state handle or NULL; *status: 0 ok, 11 no window,
// 23 window identity changed, 24 restore failed (rolled back).
// Identity binding: state[@"window"] is the ORIGINAL window captured
// before any mutation; the post-pump reacquired window must isEqual
// it, else rollback original and fail zero-touch. restore_state and
// restore_window_matches therefore always refer to the original.
void *bridge_ax_force_restore(int *status){
 @autoreleasepool{
  *status=10; if(!AXIsProcessTrusted())return NULL;
  NSArray *apps=[NSRunningApplication runningApplicationsWithBundleIdentifier:configuredBundle()];
  if(apps.count!=1){*status=apps.count?19:18;return NULL;}
  NSRunningApplication *chat=apps.firstObject;
  NSRunningApplication *front=NSWorkspace.sharedWorkspace.frontmostApplication;
  id app=CFBridgingRelease(AXUIElementCreateApplication(chat.processIdentifier));
  AXUIElementSetMessagingTimeout(AX(app),1.0);
  AXUIElementSetAttributeValue(AX(app),CFSTR("AXEnhancedUserInterface"),kCFBooleanTrue);
  if(!gObs && AXObserverCreate(chat.processIdentifier,onNotify,&gObs)==kAXErrorSuccess){
   for(NSString *n in @[@"AXValueChanged",@"AXLayoutChanged",@"AXFocusedUIElementChanged"])
    AXObserverAddNotification(gObs,AX(app),(__bridge CFStringRef)n,NULL);
   CFRunLoopAddSource(CFRunLoopGetCurrent(),AXObserverGetRunLoopSource(gObs),kCFRunLoopDefaultMode);}
  id origWin=window(app); *status=11; if(!origWin)return NULL;
  int wasMin=minimizedTri(origWin);
  int cgCandidates=0;
  int wasVisible=boundWindowOnScreen(origWin,chat.processIdentifier,&cgCandidates);
  NSArray *axWins=attr(app,@"AXWindows");
  pid_t frontPid=front.processIdentifier?:0;
  // Build+arm state BEFORE first mutation so signal/rollback paths
  // always know the original window and focus.
  NSDictionary *state=@{@"app":app,@"window":origWin,@"pid":@(chat.processIdentifier),
   @"was_minimized":@(wasMin),@"was_visible":@(wasVisible),
   @"front_pid":@(frontPid)};
  void *handle=(__bridge_retained void *)state;
  signal(SIGTERM,flagSignalExit); signal(SIGINT,flagSignalExit);
  // Visible non-frontmost: direct AX, never raise/activate.
  // Minimized/offscreen/unknown keep the 0115 restore flow.
  if(wasVisible==1 && wasMin!=1 && frontPid && frontPid!=chat.processIdentifier){
   fprintf(stderr,"sender force_restore skipped=visible_nonfront was_minimized=%d was_visible=%d\n",wasMin,wasVisible);
   *status=0; return handle;
  }
  int rc=AXUIElementSetAttributeValue(AX(origWin),kAXMinimizedAttribute,kCFBooleanFalse);
  if(rc!=kAXErrorSuccess){
   fprintf(stderr,"sender force_restore unminimize=%d was_minimized=%d was_minimized_state=%s was_visible=%d was_visible_state=%s ax_windows=%lu cg_candidates=%d\n",
   rc,wasMin,triName(wasMin),wasVisible,triName(wasVisible),
   (unsigned long)axWins.count,cgCandidates);
   rollbackRestore(origWin,wasMin,wasVisible,chat.processIdentifier,frontPid,"unminimize_failed");
   CFRelease(handle); *status=24; return NULL;
  }
  int raiseRc=AXUIElementPerformAction(AX(origWin),kAXRaiseAction);
  BOOL act=[chat activateWithOptions:0];
  fprintf(stderr,"sender force_restore unminimize=%d raise=%d activate=%d was_minimized=%d was_minimized_state=%s was_visible=%d was_visible_state=%s ax_windows=%lu cg_candidates=%d notes=%d\n",
   rc,raiseRc,act,wasMin,triName(wasMin),wasVisible,triName(wasVisible),
   (unsigned long)axWins.count,cgCandidates,gNotes);
  if(raiseRc!=kAXErrorSuccess||!act){
   rollbackRestore(origWin,wasMin,wasVisible,chat.processIdentifier,frontPid,"raise_activate_failed");
   CFRelease(handle); *status=24; return NULL;
  }
  pump(1.5);
  if(gSignalExit){ // TERM/INT during pump: rollback here, normal context
   rollbackRestore(origWin,wasMin,wasVisible,chat.processIdentifier,frontPid,"signal_exit");
   CFRelease(handle); *status=24; return NULL;
  }
  // Reacquire fresh app/window for AX refresh, but bind identity:
  // reacquired must be the original window, never a substitute.
  id app2=CFBridgingRelease(AXUIElementCreateApplication(chat.processIdentifier));
  AXUIElementSetAttributeValue(AX(app2),CFSTR("AXEnhancedUserInterface"),kCFBooleanTrue);
  (void)attr(app2,@"AXFocusedUIElement"); (void)attr(app2,@"AXMainWindow");
  id win2=window(app2);
  if(!win2||![win2 isEqual:origWin]){
   rollbackRestore(origWin,wasMin,wasVisible,chat.processIdentifier,frontPid,win2?"window_identity_changed":"window_lost_after_restore");
   CFRelease(handle); *status=win2?23:11; return NULL;
  }
  *status=0; return handle; // Rust polls signal flag, restores via bridge_ax_restore_state
 }
}
// Restore original window state + focus. Call on success/failure/timeout.
// Only re-minimize if it was minimized OR flag was lying but user had it
// minimized: caller passes forceReminimize when original state unknown-min.
// Avoid disturbing user: if frontmost changed to a third app during send,
// do not steal focus back. THE unified restore entry: normal context
// only (wrapper exit, Drop backstop, post-signal-flag check).
int bridge_ax_restore_state(void *handle,int forceReminimize){
 @autoreleasepool{
  if(!handle)return 0;
  NSDictionary *s=(__bridge NSDictionary *)handle;
  int wasMin=[s[@"was_minimized"] intValue];
  int wasVisible=[s[@"was_visible"] intValue];
  int attempted=shouldReminimize(wasMin,wasVisible,forceReminimize)?1:0;
  int rc=0;
  if(attempted)
   rc=AXUIElementSetAttributeValue(AX(s[@"window"]),kAXMinimizedAttribute,kCFBooleanTrue);
  pid_t frontPid=[s[@"front_pid"] intValue];
  NSRunningApplication *now=NSWorkspace.sharedWorkspace.frontmostApplication;
  if(frontPid && now.processIdentifier!=frontPid &&
     now.processIdentifier==[s[@"pid"] intValue]){
   NSRunningApplication *front=[NSRunningApplication runningApplicationWithProcessIdentifier:frontPid];
   if(front)[front activateWithOptions:0];
  }
  // Post-restore readback on the exact original window: attempted
  // distinguishes "not executed" from rc=0 success (0115 evidence).
  int postMin=-1,postOn=-1;
  if(attempted){
   pump(0.3);
   postMin=minimizedTri(s[@"window"]);
   int cand=0;postOn=boundWindowOnScreen(s[@"window"],[s[@"pid"] intValue],&cand);
  }
  fprintf(stderr,"sender restore_state attempted=%d reminimize_rc=%d post_minimized=%s post_onscreen=%s was_minimized_state=%s was_visible_state=%s notes=%d\n",
   attempted,rc,triName(postMin),triName(postOn),
   triName(wasMin),triName(wasVisible),gNotes);
  CFRelease(handle); return rc;
 }
}

void bridge_ax_release(void *handle){
    if(handle)CFRelease(handle);
}
#else
int main(int argc, const char *argv[]){
    @autoreleasepool {
        if(argc==2 && [[NSString stringWithUTF8String:argv[1]] isEqual:@"--self-test-editor"])
            return editorSelfTest();
        if(argc==2 && [[NSString stringWithUTF8String:argv[1]] isEqual:@"--self-test-read"])
            return readSelfTest();
        NSDictionary *req=[NSJSONSerialization JSONObjectWithData:NSFileHandle.fileHandleWithStandardInput.readDataToEndOfFile options:0 error:NULL];
        NSArray *apps=[NSRunningApplication runningApplicationsWithBundleIdentifier:configuredBundle()];

        if(![req isKindOfClass:NSDictionary.class])return 17;
        BOOL probe=[req[@"probe"] isEqual:@YES];
        BOOL reconcile=[req[@"reconcile"] isEqual:@YES] && !probe;
        BOOL readOnly=probe || reconcile || [req[@"trace"] isEqual:@YES];
        // This CLI is read-only. The single Rust ChatGPTAdapter owns sending.
        if(req[@"send"])return 17;
        if(!AXIsProcessTrusted())return 10;
        if(apps.count==0)return 18;
        if(apps.count!=1)return 19;
        NSRunningApplication *chat=apps.firstObject;
        id app=CFBridgingRelease(AXUIElementCreateApplication(chat.processIdentifier));
        AXUIElementSetMessagingTimeout(AX(app),0.6);
        if(!readOnly) AXUIElementSetAttributeValue(AX(app),CFSTR("AXEnhancedUserInterface"),kCFBooleanTrue);
        id win=window(app);
        if(!win)return 11;
        resetScan();walk(win,NO,0);
        if(broken || regions!=1 || !turns.count){
            exit12Diagnostic(@"cli_read",win,YES);
            return 12;
        }
        if(reconcile){
            // Pure-Busy (or idle) read-only echo reconcile: same
            // window/session rechecked, complete user rows, no
            // AXEnhanced/focus/press/clear/restore. Result must
            // never feed ordinary delivery/nudge/publish gates.
            if(!sessionTitle.length)return 12;
            NSArray *rrows=collectReconcile();
            if(!rrows.count)return 13;
            if(![win isEqual:window(app)])return 23;
            id min=attr(win,@"AXMinimized");
            BOOL minKnown=[min isKindOfClass:NSNumber.class] &&
                CFGetTypeID((__bridge CFTypeRef)min)==CFBooleanGetTypeID();
            NSDictionary *snap=@{@"session":sessionTitle,@"rows":rrows,
                @"busy":@(busy),
                @"minimized":minKnown?@([min boolValue]):NSNull.null,
                @"reconcile":@YES};
            NSData *json=[NSJSONSerialization dataWithJSONObject:snap options:0 error:NULL];
            fprintf(stderr,"ax_reconcile busy=%d rows=%lu minimized=%s\n",
                busy,(unsigned long)rrows.count,
                minKnown?([min boolValue]?"true":"false"):"null");
            [NSFileHandle.fileHandleWithStandardOutput writeData:json];
            return 0;
        }
        BOOL expanded=[req[@"expanded"] isEqual:@YES] && !probe;
        NSArray *rows=expanded?collectRows(0,NO):collect();
        if(!rows.count)return 13;
        if(![win isEqual:window(app)])return 23;
        if(probe){
            // Simulate the gap between the reader and the sender, read only.
            usleep(1800000);
            if(![win isEqual:window(app)])return 23;
            resetScan();
            walk(win,NO,0);
            if(broken || busy || regions!=1 || !turns.count){
                exit12Diagnostic(@"cli_probe",win,YES);
                return 12;
            }
            NSArray *second=collect();
            if(!second.count)return 13;
            if(![win isEqual:window(app)])return 23;
            return guard(rows,second,YES);
        }
        // Same snapshot contract as Sender FFI library_scan: session
        // identity (AXWebArea title) + rows from this one walk, so
        // parse_snapshot can bind Recoverable proof session. Bare
        // rows made session always None and blocked the FIFO head.
        NSDictionary *snapshot=@{@"session":sessionTitle?:@"", @"rows":rows};
        NSData *json=[NSJSONSerialization dataWithJSONObject:snapshot options:0 error:NULL];
        [NSFileHandle.fileHandleWithStandardOutput writeData:json];
        return 0;
    }
}

#endif
