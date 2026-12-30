#import <Cocoa/Cocoa.h>
#import <ApplicationServices/ApplicationServices.h>
static int notes=0;static NSDate*t0;static int firstMs=-1;
static void cb(AXObserverRef o,AXUIElementRef e,CFStringRef n,void*c){notes++;if(firstMs<0)firstMs=(int)(-[t0 timeIntervalSinceNow]*1000);fprintf(stderr,"notify %s at_ms=%d\n",[(__bridge NSString*)n UTF8String],(int)(-[t0 timeIntervalSinceNow]*1000));}
static id attr(id e,NSString*k){CFTypeRef v=NULL;if(!e||AXUIElementCopyAttributeValue((__bridge AXUIElementRef)e,(__bridge CFStringRef)k,&v))return nil;return CFBridgingRelease(v);}
static id editor=nil;static id sendBtn=nil;static int sends=0,sendEnabled=0;
static void walk(id e,int d){if(d>120)return;NSString*r=attr(e,@"AXRole");NSString*t=attr(e,@"AXTitle");if(!t.length)t=attr(e,@"AXDescription");
 if([r isEqual:@"AXTextArea"]&&([t isEqual:@"Ask ChatGPT"]||[t isEqual:@"Work with ChatGPT"]))editor=e;
 if([r isEqual:@"AXButton"]&&[t isEqual:@"Send"]){sendBtn=e;sends++;if([attr(e,@"AXEnabled") boolValue])sendEnabled++;}
 for(id c in attr(e,@"AXChildren")?:@[])walk(c,d+1);}
static void pump(double s){NSDate*end=[NSDate dateWithTimeIntervalSinceNow:s];while([end timeIntervalSinceNow]>0)CFRunLoopRunInMode(kCFRunLoopDefaultMode,0.05,false);}
int main(){@autoreleasepool{
 NSRunningApplication*muse=[NSRunningApplication runningApplicationsWithBundleIdentifier:@"com.meta.endo"].firstObject;
 [muse activateWithOptions:0];[NSThread sleepForTimeInterval:1];
 NSRunningApplication*chat=[NSRunningApplication runningApplicationsWithBundleIdentifier:@"com.openai.codex"].firstObject;
 id app=CFBridgingRelease(AXUIElementCreateApplication(chat.processIdentifier));
 AXUIElementSetAttributeValue((__bridge AXUIElementRef)app,CFSTR("AXEnhancedUserInterface"),kCFBooleanTrue);
 AXObserverRef obs=NULL;AXObserverCreate(chat.processIdentifier,cb,&obs);
 for(NSString*n in @[@"AXValueChanged",@"AXLayoutChanged",@"AXFocusedUIElementChanged"])
  fprintf(stderr,"add %s=%d\n",[n UTF8String],AXObserverAddNotification(obs,(__bridge AXUIElementRef)app,(__bridge CFStringRef)n,NULL));
 CFRunLoopAddSource(CFRunLoopGetCurrent(),AXObserverGetRunLoopSource(obs),kCFRunLoopDefaultMode);
 id win=[attr(app,@"AXWindows") firstObject];
 fprintf(stderr,"start front=%s minimized=%d\n",[NSWorkspace.sharedWorkspace.frontmostApplication.bundleIdentifier UTF8String],[attr(win,@"AXMinimized") boolValue]);
 for(int i=1;i<=1;i++){
  editor=nil;sends=sendEnabled=0;walk(win,0);
  fprintf(stderr,"round=%d draft_len=%lu front=%s\n",i,(unsigned long)[attr(editor,@"AXValue") length],[NSWorkspace.sharedWorkspace.frontmostApplication.bundleIdentifier UTF8String]);
  notes=0;firstMs=-1;t0=[NSDate date];
  int rc=AXUIElementSetAttributeValue((__bridge AXUIElementRef)editor,kAXValueAttribute,CFSTR("BRIDGE-0122-PRESS-TEST-01"));
  pump(2);
  editor=nil;sends=sendEnabled=0;walk(win,0);
  fprintf(stderr,"round=%d write_rc=%d first_ms=%d notes=%d draft_len=%lu sends=%d sendEnabled=%d front=%s\n",i,rc,firstMs,notes,(unsigned long)[attr(editor,@"AXValue") length],sends,sendEnabled,[NSWorkspace.sharedWorkspace.frontmostApplication.bundleIdentifier UTF8String]);
  notes=0;firstMs=-1;t0=[NSDate date];
  int crc=AXUIElementSetAttributeValue((__bridge AXUIElementRef)editor,kAXValueAttribute,CFSTR("BRIDGE-0122-PRESS-TEST-01"));
  pump(1.5);
  fprintf(stderr,"round=%d write2_rc=%d first_ms=%d notes=%d draft_len=%lu front=%s\n",i,crc,firstMs,notes,(unsigned long)[attr(editor,@"AXValue") length],[NSWorkspace.sharedWorkspace.frontmostApplication.bundleIdentifier UTF8String]);
 }
 editor=nil;sends=sendEnabled=0;walk(win,0);
  fprintf(stderr,"prepress draft=%s sends=%d enabled=%d minimized=%d front=%s\n",[attr(editor,@"AXValue") UTF8String],sends,sendEnabled,[attr(win,@"AXMinimized") boolValue],[NSWorkspace.sharedWorkspace.frontmostApplication.bundleIdentifier UTF8String]);
  int prc=AXUIElementPerformAction((__bridge AXUIElementRef)sendBtn,kAXPressAction);
  fprintf(stderr,"press_rc=%d\n",prc);
  for(int t=0;t<6;t++){pump(t==0?0.1:t==1?0.4:t==2?0.5:t==3?2:t==4?2:5);editor=nil;sends=0;walk(win,0);fprintf(stderr,"check%d draft_len=%lu sends=%d minimized=%d front=%s\n",t,(unsigned long)[attr(editor,@"AXValue") length],sends,[attr(win,@"AXMinimized") boolValue],[NSWorkspace.sharedWorkspace.frontmostApplication.bundleIdentifier UTF8String]);}
 return 0;}}
