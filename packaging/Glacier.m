#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <ImageIO/ImageIO.h>
#if __MAC_OS_X_VERSION_MAX_ALLOWED < 260000
#error macOS 26+ SDK required to compile the native glass
#endif
#import <objc/runtime.h>

// Layer order: opaque window -> opaque private artwork -> dimmed reading surface ->
// Apple glass -> GPUI Metal glyphs, selection, ASCII and controls. No desktop sampling.
// This view is purely decoration. The sole event target and first responder is GPUI.
@interface GLGraphitePlane : NSView
@property(nonatomic, strong) CAGradientLayer *reader;
@property(nonatomic, strong) CALayer *paper;
@property(nonatomic, strong) id originImage;
@property(nonatomic, strong) id previousImage;
@property(nonatomic) BOOL site;
@property(nonatomic, strong) NSView *well;
@property(nonatomic, strong) NSView *tab;
@property(nonatomic) BOOL reduced;
@end
@implementation GLGraphitePlane
- (BOOL)isFlipped { return YES; }
- (BOOL)isOpaque { return YES; }
- (NSView *)hitTest:(NSPoint)where { return nil; }
- (BOOL)acceptsFirstResponder { return NO; }
- (BOOL)isAccessibilityElement { return NO; }
@end

static char kPlane;
static NSColor *color(unsigned hex, CGFloat opacity) {
    return [NSColor colorWithSRGBRed:((hex>>16)&255)/255.0 green:((hex>>8)&255)/255.0 blue:(hex&255)/255.0 alpha:opacity];
}
static GLGraphitePlane *plane(NSView *front) { return objc_getAssociatedObject(front,&kPlane); }
static void replaceFrame(NSView *v, NSRect r) {
    if (v && !NSEqualRects(v.frame, r)) v.frame = r;
}
API_AVAILABLE(macos(26.0))
static NSGlassEffectView *surface(CGFloat radius, BOOL interactive) {
    NSGlassEffectView *v = [[NSGlassEffectView alloc] initWithFrame:NSMakeRect(0,0,120,32)];
    v.style = NSGlassEffectViewStyleRegular;
    v.cornerRadius = radius;
#if __MAC_OS_X_VERSION_MAX_ALLOWED >= 270000
    if (@available(macOS 27.0,*)) v.effectIsInteractive = interactive;
#endif
    v.contentView = [[NSView alloc] initWithFrame:v.bounds];
    v.contentView.autoresizingMask = NSViewWidthSizable|NSViewHeightSizable;
    v.hidden = YES;
    return v;
}
// Cache one decoded backdrop per appearance, and make the palette switch atomic.
// Decorations never receive events. The reading surface uses the exact opaque uh-bg.
static BOOL recolor(GLGraphitePlane *base, const unsigned char *art, size_t count,
                    BOOL site, unsigned bg, unsigned raised, unsigned text) {
    if (base.paper.contents && base.site==site) return YES;
    id texture=site ? base.originImage : base.previousImage;
    if (!texture) {
        NSData *png = [NSData dataWithBytes:art length:count];
        CGImageSourceRef src=CGImageSourceCreateWithData((__bridge CFDataRef)png,NULL);
        if (!src) return NO;
        texture=CFBridgingRelease(CGImageSourceCreateImageAtIndex(src,0,NULL));
        CFRelease(src);
        if (!texture) return NO;
        if (site) base.originImage=texture; else base.previousImage=texture;
    }
    base.site=site;
    base.layer.backgroundColor=color(site?raised:0x262b36,1).CGColor;
    base.layer.borderColor=color(site?text:0xd0e5ff,site?.12:.17).CGColor;
    base.paper.contents=texture;
    CAGradientLayer *r=base.reader;
    r.borderColor=color(site?text:0xb7d2ef,site?.06:.098).CGColor;
    r.backgroundColor=site ? color(bg,1).CGColor : NULL;
    r.colors=site?nil:@[(__bridge id)color(0x141720,.55).CGColor,(__bridge id)color(0x15181f,.50).CGColor,(__bridge id)color(0x1b1d24,.45).CGColor];
    return YES;
}
static GLGraphitePlane *install(NSView *front) {
    NSView *parent=front.superview;
    if (!parent || !front.window || !front.window.isOpaque) return nil;
    GLGraphitePlane *base=[[GLGraphitePlane alloc] initWithFrame:front.frame];
    base.autoresizingMask=NSViewWidthSizable|NSViewHeightSizable;
    base.appearance=[NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    base.wantsLayer=YES;
    base.layer.opaque=YES;
    base.layer.borderWidth=.5;
    base.layer.cornerRadius=16;
    CALayer *paper = [CALayer layer];
    paper.frame=base.bounds;
    paper.autoresizingMask=kCALayerWidthSizable|kCALayerHeightSizable;
    base.paper=paper;
    paper.opaque=YES;
    paper.contentsGravity=kCAGravityResize;
    [base.layer addSublayer:paper];
    CAGradientLayer *r=[CAGradientLayer layer];
    r.startPoint=CGPointMake(.45,0); r.endPoint=CGPointMake(.55,1);
    r.locations=@[@0,@.67,@1];
    r.cornerRadius=16;
    r.borderWidth=.65;
    [base.layer addSublayer:r];
    base.reader=r;
    [parent addSubview:base positioned:NSWindowBelow relativeTo:front];
    objc_setAssociatedObject(front,&kPlane,base,OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    return base;
}
// All rectangles are in points with origin at the top left, exactly like GPUI.
int gl_sync(void *raw, const unsigned char *art, size_t len, int solid, int still,
            double x, double y, double w, double h, double col, double tray, double foot, double radius, int showTab,
            int site, unsigned bg, unsigned raised, unsigned text) {
    NSView *front=(__bridge NSView *)raw;
    if (!front || !NSThread.isMainThread || !front.window.isOpaque) return 0;
    GLGraphitePlane *base=plane(front);
    if (solid) {
        if(base) {
            base.hidden=YES;
            [base.well removeFromSuperview]; base.well=nil;
            [base.tab removeFromSuperview]; base.tab=nil;
        }
        return 0;
    }
    if (@available(macOS 26.0,*)) {
        if (!base) base=install(front);
        if (!base || base.superview!=front.superview) return 0;
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        if (!recolor(base,art,len,site!=0,bg,raised,text)) {
            base.hidden=YES;
            [CATransaction commit];
            return 0;
        }
        if(base.hidden) base.hidden=NO;
        replaceFrame(base,front.frame);
        CGRect r=CGRectMake(x,y,w,h);
        if (!CGRectEqualToRect(base.reader.frame,r)) base.reader.frame=r;
        if (!base.well) {
            base.well=surface(radius,!still);
            base.tab=surface(15.5,!still);
            [base addSubview:base.well];
            [base addSubview:base.tab];
            base.reduced=still;
        }
        if (base.reduced!=still) {
#if __MAC_OS_X_VERSION_MAX_ALLOWED >= 270000
            if (@available(macOS 27.0,*)) {
                ((NSGlassEffectView *)base.well).effectIsInteractive=!still;
                ((NSGlassEffectView *)base.tab).effectIsInteractive=!still;
            }
#endif
            base.reduced=still;
        }
        NSGlassEffectView *well=(NSGlassEffectView *)base.well;
        if (well.cornerRadius!=radius) well.cornerRadius=radius;
        if (tray > 0) replaceFrame(well, NSMakeRect(x+(w-col)*.5,y+h-foot-tray,col,tray));
        if (well.hidden != (tray <= 0)) well.hidden = (tray <= 0);
        if (!showTab && !base.tab.hidden) base.tab.hidden=YES;
        [CATransaction commit];
        return 1;
    }
    return 0;
}
void gl_tab(void *raw, double x,double y,double w,double h) {
    GLGraphitePlane *base=plane((__bridge NSView *)raw);
    if (!base || base.hidden || !base.tab || w<=0 || h<=0) return;
    [CATransaction begin]; [CATransaction setDisableActions:YES];
    replaceFrame(base.tab,NSMakeRect(x,y,w,h));
    if(base.tab.hidden) base.tab.hidden=NO;
    [CATransaction commit];
}


// AppKit runs its own menu tracking loop. Never run it inside a GPUI entity borrow.
// The result is a small tag owned only by the view, not a pointer back into Rust.
static char kPopup;
@interface GEPopup : NSObject
@property(nonatomic) int result;
@end
@implementation GEPopup
- (void)pick:(NSMenuItem *)item { self.result=(int)item.tag; }
@end
// One line of the menu. Those of depth 1 are the submenu of the line above them.
typedef struct {
    const char *label;
    const uint8_t *svg;
    size_t size;
    const char *key;
    int mods, depth, flags;
} GELine;
enum { GEEnabled=1, GEChecked=2, GERule=4 };
static NSImage *icon(const GELine *line) {
    if (!line->size) return nil;
    NSImage *image=[[NSImage alloc] initWithData:[NSData dataWithBytes:line->svg length:line->size]];
    CGFloat side=MAX(image.size.width,image.size.height);
    if (side<=0) return nil;
    image.size=NSMakeSize(image.size.width*16/side,image.size.height*16/side);
    image.template=YES;
    return image;
}
static NSMenu *list(NSString *title) {
    NSMenu *menu=[[NSMenu alloc] initWithTitle:title];
    menu.autoenablesItems=NO;
    return menu;
}
// Answers with the position of the chosen line, from 1.
int ge_menu(void *raw, double x, double y, const GELine *lines, size_t count) {
    NSView *front=(__bridge NSView *)raw;
    if (!NSThread.isMainThread || !front.window || objc_getAssociatedObject(front,&kPopup)) return 0;
    GEPopup *answer=[GEPopup new];
    NSMenu *menu=list(@"Conversation");
    NSMenuItem *parent=nil;
    for (size_t i=0;i<count;i++) {
        const GELine *line=lines+i;
        NSMenuItem *item=[[NSMenuItem alloc] initWithTitle:@(line->label) action:@selector(pick:) keyEquivalent:@(line->key)];
        item.keyEquivalentModifierMask=(line->mods&1?NSEventModifierFlagCommand:0)|(line->mods&2?NSEventModifierFlagShift:0)
            |(line->mods&4?NSEventModifierFlagOption:0)|(line->mods&8?NSEventModifierFlagControl:0);
        item.tag=(NSInteger)i+1;
        item.target=answer;
        item.enabled=(line->flags&GEEnabled)!=0;
        item.state=line->flags&GEChecked?NSControlStateValueOn:NSControlStateValueOff;
        item.image=icon(line);
#if __MAC_OS_X_VERSION_MAX_ALLOWED >= 270000
        // macOS 27 hides them otherwise.
        if (@available(macOS 27.0,*)) item.preferredImageVisibility=NSMenuItemImageVisibilityVisible;
#endif
        NSMenu *into=menu;
        if (line->depth && parent) {
            if (!parent.submenu) parent.submenu=list(parent.title);
            into=parent.submenu;
        } else parent=item;
        if (line->flags&GERule && into.numberOfItems) [into addItem:NSMenuItem.separatorItem];
        [into addItem:item];
    }
    objc_setAssociatedObject(front,&kPopup,answer,OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    __weak NSView *view=front;
    dispatch_async(dispatch_get_main_queue(),^{
        NSView *v=view;
        if (!v.window.isVisible || !v.window.isKeyWindow) {answer.result=-1;return;}
        NSPoint pos=NSMakePoint(x,v.isFlipped?y:v.bounds.size.height-y);
        [menu popUpMenuPositioningItem:nil atLocation:pos inView:v];
        if (!answer.result) answer.result=-1;
    });
    return 1;
}
int ge_choice(void *raw) {
    NSView *v=(__bridge NSView *)raw;
    GEPopup *answer=objc_getAssociatedObject(v,&kPopup);
    if (!answer) return -1;
    int tag=answer.result;
    if (tag) objc_setAssociatedObject(v,&kPopup,nil,OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    return tag;
}

