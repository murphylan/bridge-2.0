// One bounded macOS worker per operation. Read AX text directly without scrolling or focus changes.
#include <unistd.h>
#include <stdio.h>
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
    id w=attr(app,@"AXFocusedWindow");
    if(w && [wins containsObject:w]) return w;
    return wins.count==1?wins.firstObject:nil;
}
static NSMutableArray *turns;
static id editor, sendButton;
static NSString *sessionTitle;
static int regions, editors, sends;
static NSUInteger cleanedRows, cleanedParts;
static BOOL busy, broken;
static NSUInteger brokenDepthCount, brokenRoleCount;

static void walk(id e, BOOL inside, int depth) {
    if(depth>120){broken=YES;brokenDepthCount++;return;}
    NSString *role=attr(e,@"AXRole");
    if(!role){broken=YES;brokenRoleCount++;return;}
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
        if(label && [@[@"Stop",@"Stop generating",@"Stop streaming"] containsObject:label]) busy=YES;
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
        turns=[NSMutableArray array];regions=editors=sends=0;editor=sendButton=nil;
        sessionTitle=nil;broken=busy=NO;
        walk(win,NO,0);
        *status=12;
        if(broken || regions!=1 || !turns.count)return NULL;
        NSArray *rows=collectRows(0,busy);
        *status=13;
        if(!rows.count)return NULL;
        *status=23;
        if(![win isEqual:window(app)])return NULL;
        id draft=editors==1?attr(editor,@"AXValue"):nil;
        NSDictionary *data=@{@"session":sessionTitle?:@"", @"busy":@(busy),
            @"editors":@(editors), @"sends":@(sends), @"rows":rows,
            @"draft":[draft isKindOfClass:NSString.class]?draft:NSNull.null};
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
    id el=s[which==0?@"editor":@"send"];
    return el==NSNull.null?NULL:(__bridge void *)el;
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
void bridge_ax_release(void *handle){
    if(handle)CFRelease(handle);
}
#else
static id boolOrNull(id v){
    return v && CFGetTypeID((__bridge CFTypeRef)v)==CFBooleanGetTypeID() ? v : NSNull.null;
}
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
        BOOL diagnostic=[req[@"diagnostic"] isEqual:@YES];
        if(diagnostic && probe)return 17;
        BOOL readOnly=probe || [req[@"trace"] isEqual:@YES];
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
        id minBefore=diagnostic?boolOrNull(attr(win,@"AXMinimized")):nil;
        id winsBefore=diagnostic?attr(app,@"AXWindows"):nil;
        BOOL focusedBefore=diagnostic && attr(app,@"AXFocusedWindow")!=nil;
        turns=[NSMutableArray array];walk(win,NO,0);
        // Temporary isolated diagnostic: emit only structural counts and flags,
        // keeping the ordinary Reader condition and exit code unchanged.
        if(diagnostic){
            BOOL expanded=[req[@"expanded"] isEqual:@YES];
            BOOL rejected=broken || busy || regions!=1 || !turns.count;
            NSArray *rows=rejected?nil:(expanded?collectRows(0,NO):collect());
            BOOL same=[win isEqual:window(app)];
            int code=rejected?12:!rows.count?13:!same?23:0;
            NSDictionary *stats=@{@"exit_code":@(code), @"trace":@(readOnly),
                @"minimized_before":minBefore, @"minimized_after":boolOrNull(attr(win,@"AXMinimized")),
                @"window_count":[winsBefore isKindOfClass:NSArray.class]?@([winsBefore count]):NSNull.null,
                @"focused_window_present":@(focusedBefore), @"same_window_after":@(same),
                @"broken":@(broken), @"broken_depth_count":@(brokenDepthCount), @"broken_role_count":@(brokenRoleCount),
                @"busy":@(busy), @"regions":@(regions), @"turns":@(turns.count),
                @"editors":@(editors), @"sends":@(sends), @"rows":rows?@(rows.count):NSNull.null};
            NSData *json=[NSJSONSerialization dataWithJSONObject:stats options:0 error:NULL];
            if(json)[NSFileHandle.fileHandleWithStandardOutput writeData:json];
            return code;
        }
        if(broken || busy || regions!=1 || !turns.count)return 12;
        BOOL expanded=[req[@"expanded"] isEqual:@YES] && !probe;
        NSArray *rows=expanded?collectRows(0,NO):collect();
        if(!rows.count)return 13;
        if(![win isEqual:window(app)])return 23;
        if(probe){
            // Simulate the gap between the reader and the sender, read only.
            usleep(1800000);
            if(![win isEqual:window(app)])return 23;
            [turns removeAllObjects];regions=editors=sends=0;editor=sendButton=nil;
            walk(win,NO,0);
            if(broken || busy || regions!=1 || !turns.count)return 12;
            NSArray *second=collect();
            if(!second.count)return 13;
            if(![win isEqual:window(app)])return 23;
            return guard(rows,second,YES);
        }
        NSData *json=[NSJSONSerialization dataWithJSONObject:rows options:0 error:NULL];
        [NSFileHandle.fileHandleWithStandardOutput writeData:json];
        return 0;
    }
}

#endif
