#!/usr/bin/python3
import sys,json,base64
def send(**obj):
 print(json.dumps(obj),flush=True)
for line in sys.stdin:
 req=json.loads(line)
 m=req['method']
 if m=='initialized':continue
 if m=='initialize':result={}
 elif m=='account/read':result={'account':{'type':'chatgpt'}}
 elif m=='thread/start':
  assert req['params']['ephemeral'] and req['params']['model']=='vision'
  result={'thread':{'id':'mock'}}
 elif m=='turn/start':
  txt,img=req['params']['input']
  assert txt['type']=='text' and 'LaTeX' in txt['text'] and img['type']=='image'
  assert base64.b64decode(img['url'].split(',')[1]).startswith(b'\x89PNG')
  send(id=req['id'],result={})
  send(method='item/agentMessage/delta',params={'threadId':'mock','delta':'x'})
  send(method='item/completed',params={'threadId':'mock','item':{'type':'agentMessage','text':'$$x^2$$'}})
  send(method='turn/completed',params={'threadId':'mock','turn':{'status':'completed'}})
  continue
 else:raise AssertionError(m)
 send(id=req['id'],result=result)
