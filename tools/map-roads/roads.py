"""Finds the roads in the HUD's map picture for the route planner.

Run from the repo root (needs numpy, scipy, Pillow):
    python3 tools/map-roads/roads.py
It writes roads.txt, whose text goes into
frontend/src/tabs/scenes/planner/roads.ts.
"""
import numpy as np
from PIL import Image
from scipy import ndimage as nd
im=np.asarray(Image.open('src-tauri/hud-assets/map.jpg').convert('RGB')).astype(int)
r,g,b=im[...,0],im[...,1],im[...,2]
m=(r>185)&(g>140)&(r-b>30)
print(im.shape,m.mean())
S=4;H,W=im.shape[0]//S,im.shape[1]//S
c=m[:H*S,:W*S].reshape(H,S,W,S).sum((1,3))>=2
l,n=nd.label(nd.binary_dilation(c),np.ones((3,3)));sz=nd.sum(c,l,range(n+1));keep=sz>=150
c&=keep[l]
print(W,H,c.mean(),n,keep.sum(),sorted(sz)[-8:])
f=c.ravel();e=np.flatnonzero(np.diff(np.r_[0,f.astype(int),0]));runs=np.diff(np.r_[0,e])
A='0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ-_'
def enc(v):
    # <60 one char; else '.'-prefixed base64 3 chars
    return A[v] if v<63 else '_'+A[v>>12&63]+A[v>>6&63]+A[v&63]
s=''.join(enc(int(v)) for v in runs);open('roads.txt','w').write(s);print(len(runs),len(s),runs.max())
