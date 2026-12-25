#import <Cocoa/Cocoa.h>
#import <PDFKit/PDFKit.h>

void *ink_pdf_open(const char *path, size_t page) {
    PDFDocument *doc = [[PDFDocument alloc] initWithURL:[NSURL fileURLWithPath:@(path)]];
    if (!doc || [doc isLocked] || doc.pageCount == 0) return NULL;
    PDFView *v = [[PDFView alloc] initWithFrame:NSMakeRect(0,0,480,620)];
    v.document = doc;
    v.displayMode = kPDFDisplaySinglePageContinuous;
    v.autoScales = YES;
    if (page > 1 && page <= doc.pageCount) [v goToPage:[doc pageAtIndex:page-1]];
    return (__bridge_retained void *)v;
}
void ink_pdf_close(void *p) {
    PDFView *v = (__bridge_transfer PDFView *)p;
    [v removeFromSuperview];
}
void ink_pdf_frame(void *p, void *parent, double x,double y,double width,double height) {
    PDFView *v = (__bridge PDFView *)p;
    NSView *host = (__bridge NSView *)parent;
    if (!host) { [v removeFromSuperview]; return; }
    NSRect frame = NSMakeRect(x,host.isFlipped ? y : NSHeight(host.bounds)-y-height,width,height);
    if (!NSEqualRects(v.frame,frame)) v.frame=frame;
    if (v.superview != host) [host addSubview:v];
}
char *ink_pdf_selection(void *p,size_t *page){
    PDFView *v=(__bridge PDFView *)p;
    PDFSelection *s=v.currentSelection;
    PDFPage *first=s.pages.firstObject ?: v.currentPage;
    *page=first ? [v.document indexForPage:first]+1 : 1;
    return strdup(s.string.UTF8String ?: "");
}
int ink_pdf_action(void *p,int action,const char *text){
    PDFView *v=(__bridge PDFView *)p;
    switch(action){
#ifdef INKSTONE_TEST
        case 99: {
            PDFPage *first = [v.document pageAtIndex:0];
            PDFSelection *selection = [first selectionForRange:NSMakeRange(0,MIN(first.numberOfCharacters,8))];
            [v setCurrentSelection:selection animate:NO];
            return selection != nil;
        }
#endif
        case 0: [v goToPreviousPage:nil];return 1;
        case 1: [v goToNextPage:nil];return 1;
        case 2: [v zoomIn:nil];return 1;
        case 3: [v zoomOut:nil];return 1;
        case 7: {
            NSData *data=v.document.dataRepresentation;
            return [data writeToFile:@(text) options:NSDataWritingWithoutOverwriting error:nil];
        }
    }
    if (!v.document.allowsCommenting) return 0;
    BOOL changed=NO;
    for (PDFSelection *line in v.currentSelection.selectionsByLine) {
        PDFPage *page=line.pages.firstObject;
        if (!page) continue;
        NSRect rect=[line boundsForPage:page];
        if(NSIsEmptyRect(rect)) continue;
        PDFAnnotationSubtype type=action==4 ? PDFAnnotationSubtypeHighlight : action==5 ? PDFAnnotationSubtypeUnderline : PDFAnnotationSubtypeText;
        if(action==6) rect=NSMakeRect(NSMaxX(rect)-16,NSMinY(rect),18,18);
        PDFAnnotation *a=[[PDFAnnotation alloc] initWithBounds:rect forType:type withProperties:nil];
        if(action==6) a.contents=@(text);
        a.color=action==5 ? NSColor.systemRedColor : NSColor.yellowColor;
        [page addAnnotation:a];
        changed=YES;
        if(action==6) break;
    }
    return changed;
}
