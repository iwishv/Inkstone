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
    return strdup(v.document.allowsCopying ? (s.string.UTF8String ?: "") : "");
}
size_t ink_pdf_page(void *p){
    PDFView *v=(__bridge PDFView *)p;
    return v.currentPage ? [v.document indexForPage:v.currentPage]+1 : 1;
}
double ink_pdf_scale(void *p,double scale){
    PDFView *v=(__bridge PDFView *)p;
    if(scale>0){v.autoScales=NO;v.scaleFactor=scale;}
    return v.autoScales ? 0 : v.scaleFactor;
}
int ink_pdf_range(void *p,size_t *range,int restore){
    PDFView *v=(__bridge PDFView *)p;
    if(!restore){
        PDFSelection *s=v.currentSelection;
        PDFPage *a=s.pages.firstObject,*b=s.pages.lastObject;
        if(!a || !b || ![s numberOfTextRangesOnPage:a] || ![s numberOfTextRangesOnPage:b])return 0;
        NSRange first=[s rangeAtIndex:0 onPage:a];
        NSRange last=[s rangeAtIndex:[s numberOfTextRangesOnPage:b]-1 onPage:b];
        if(!last.length)return 0;
        range[0]=[v.document indexForPage:a]+1; range[1]=first.location;
        range[2]=[v.document indexForPage:b]+1; range[3]=NSMaxRange(last)-1;
        return 1;
    }
    if(!range[0] || range[0]>range[2] || range[2]>v.document.pageCount)return 0;
    PDFPage *a=[v.document pageAtIndex:range[0]-1],*b=[v.document pageAtIndex:range[2]-1];
    if(range[1]>=a.numberOfCharacters || range[3]>=b.numberOfCharacters || (a==b && range[1]>range[3]))return 0;
    PDFSelection *s=[v.document selectionFromPage:a atCharacterIndex:range[1] toPage:b atCharacterIndex:range[3]];
    if(!s)return 0;
    [v setCurrentSelection:s animate:NO];
    if(restore==2)[v scrollSelectionToVisible:nil];
    return 1;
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
        case 20: {
            NSInteger page=[@(text) integerValue];
            if(page<1 || page>v.document.pageCount)return 0;
            [v clearSelection];
            [v goToPage:[v.document pageAtIndex:page-1]];
            return 1;
        }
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
        a.color=action==5 ? NSColor.systemRedColor : action==15 ? NSColor.systemGreenColor : action==16 ? NSColor.systemBlueColor : NSColor.yellowColor;
        [page addAnnotation:a];
        changed=YES;
        if(action==6) break;
    }
    return changed;
}
