"""Run from the repository root to bake the shared capybara mesh."""
import json
import struct
from math import cos, sin, pi, hypot
from pathlib import Path

vertices = []
indices = []


def surface(point, material, joint, columns=12, rows=8):
  for j in range(rows + 1):
    for i in range(columns + 1):
      vertices.append((*point(i * 2 * pi / columns, j / rows), material, joint))
      if i and j:
        a = len(vertices) - 1
        b = a - columns - 1
        indices.extend([b - 1, b, a, b - 1, a, a - 1])


def oval(center, axes, material=1, joint=1, angle=0, power=1, detail=12):
  def point(u, v):
    lat = pi * (v - .5)
    direction = (cos(u)*cos(lat), sin(lat), -sin(u)*cos(lat))
    offsets = [a * n * abs(n)**(power-1) if n else 0 for a, n in zip(axes, direction)]
    normal = [n * abs(n)**(1-power) / a for a, n in zip(axes, direction)]
    def rotate(x, y, z):
      return (x*cos(angle)-y*sin(angle), y*cos(angle)+x*sin(angle), z)
    return (*[a+b for a,b in zip(center, rotate(*offsets))],
            *[n/hypot(*normal) for n in rotate(*normal)])
  surface(point, material, joint, detail, detail//2)


def limb(a, b, radius, material=1, joint=1):
  axis = [x-y for x,y in zip(b,a)]
  x,y,z = [n/hypot(*axis) for n in axis]
  h = hypot(x,y)
  def point(u,v):
    angle = pi*(v-.5)
    side = cos(u)*cos(angle)
    up = sin(u)*cos(angle)
    t = sin(angle)
    normal = (t*x-side*y/h-up*z*x/h, t*y+side*x/h-up*z*y/h, t*z+up*h)
    return (*[c+radius*n for c,n in zip(a if v<.5 else b,normal)],*normal)
  surface(point, material, joint, 10, 7)


def block(center, half, material, joint):
  faces = [
    ((1, 0, 0), [(1, -1, -1), (1, 1, -1), (1, 1, 1), (1, -1, 1)]),
    ((-1, 0, 0), [(-1, -1, 1), (-1, 1, 1), (-1, 1, -1), (-1, -1, -1)]),
    ((0, 1, 0), [(-1, 1, -1), (-1, 1, 1), (1, 1, 1), (1, 1, -1)]),
    ((0, -1, 0), [(-1, -1, 1), (-1, -1, -1), (1, -1, -1), (1, -1, 1)]),
    ((0, 0, 1), [(-1, -1, 1), (1, -1, 1), (1, 1, 1), (-1, 1, 1)]),
    ((0, 0, -1), [(1, -1, -1), (-1, -1, -1), (-1, 1, -1), (1, 1, -1)]),
  ]
  for normal, corners in faces:
    start = len(vertices)
    for corner in corners:
      position = tuple(c + s * h for c, s, h in zip(center, corner, half))
      vertices.append((*position, *normal, material, joint))
    indices.extend((start, start + 1, start + 2, start, start + 2, start + 3))


def fruit(center, radius, joint):
  x, y, z = center
  oval((x, y, z), (radius, radius * .9, radius), 3, joint, detail=16)
  oval((x + radius * .35, y + radius * 1.1, z),
       (radius * .45, radius * .09, radius * .22), 4, joint, angle=-.5)
  limb((x, y + radius * .8, z), (x, y + radius * 1.05, z), radius * .06, 4, joint)


oval((-.72,-.18,0),(1.05,.68,.74),joint=0,detail=24)
limb((-.45,.2,0),(-.05,.62,0),.42,1,0)
oval((-.22,.04,0),(.52,.43,.44),detail=24)
oval((.32,-.05,0),(.44,.31,.31),power=.58,detail=24)
for side in [-1,1]:
  limb((-.1,0,.5*side),(1 if side>0 else 1.05,.34,.25*side),.13,1,2 if side>0 else 3)
  oval((-.5,.42,.3*side),(.13,.15,.09))
  oval((-.455,.42,.335*side),(.07,.09,.06),16)
  oval((.74,.10,.11*side),(.04,.06,.05),17)
  limb((-.015,.17,.4*side),(.135,.17,.4*side),.036,17,4)
  limb((-.06,.2,.47*side),(-.42,.28,.42*side),.02,13)
limb((.25,.24,.45),(.33,.27,.20),.022,13)


def rim(u,v):
  angle = 2*pi*v
  r = .165+.024*cos(angle)
  return (.1+r*cos(u),.17+r*sin(u),.47+.024*sin(angle),
          cos(u)*cos(angle),sin(u)*cos(angle),sin(angle))


surface(rim,13,1,28,6)
fruit((-.2, .7, 0), .3, 5)

# Props share one draw call. Their joint tags select the matching instance.
block((-.2, .53, 0), (.34, .075, .27), 5, 6)
block((-.2, .67, 0), (.33, .07, .26), 5, 6)
for z in [-.16, .16]:
  block((-.2, .67, z), (.332, .072, .035), 14, 6)

oval((-.2, .63, 0), (.3, .2, .22), 6, 7, detail=16)
oval((-.06, .71, 0), (.17, .17, .17), 6, 7, detail=16)
oval((.14, .68, 0), (.1, .035, .08), 7, 7, detail=12)
for side in [-1, 1]:
  oval((.02, .76, .12 * side), (.035, .04, .025), 2, 7, detail=8)

fruit((-.2, .63, 0), .22, 8)
fruit((-.19, .95, 0), .15, 8)

# Positions fit in a two-unit radius. Pad each attribute to four-byte alignment.
positions = [tuple(round(c * 32767 / 2) for c in v[:3]) for v in vertices]
data = bytearray()
for position, vertex in zip(positions, vertices):
  normal = [round(n * 127) for n in vertex[3:6]]
  data.extend(struct.pack('<3h2x3b1x2B2x', *position, *normal, *vertex[6:]))
offset = len(data)
data += struct.pack(f'<{len(indices)}H',*indices)
data += bytes(-len(data)%4)
bounds = list(zip(*positions))
doc = {
  'asset': {'version':'2.0'}, 'scene':0, 'scenes':[{'nodes':[0]}], 'nodes':[{'mesh':0,'scale':[2,2,2]}],
  'extensionsUsed':['KHR_mesh_quantization'], 'extensionsRequired':['KHR_mesh_quantization'],
  'meshes':[{'primitives':[{'attributes':{'POSITION':0,'NORMAL':1,'_PART':2},'indices':3}]}],
  'buffers':[{'byteLength':len(data)}],
  'bufferViews':[{'buffer':0,'byteStride':16,'byteLength':offset,'target':34962},
                 {'buffer':0,'byteOffset':offset,'byteLength':len(indices)*2,'target':34963}],
  'accessors':[
    {'bufferView':0,'componentType':5122,'normalized':True,'count':len(vertices),'type':'VEC3',
     'min':list(map(min,bounds)),'max':list(map(max,bounds))},
    {'bufferView':0,'byteOffset':8,'componentType':5120,'normalized':True,'count':len(vertices),'type':'VEC3'},
    {'bufferView':0,'byteOffset':12,'componentType':5121,'count':len(vertices),'type':'VEC2'},
    {'bufferView':1,'componentType':5123,'count':len(indices),'type':'SCALAR'}]
}
meta = json.dumps(doc,separators=(',',':')).encode()
meta += b' '*(-len(meta)%4)
header = struct.pack('<4sIII4s',b'glTF',2,28+len(meta)+len(data),len(meta),b'JSON')
Path(__file__).with_suffix('.glb').write_bytes(header+meta+struct.pack('<I4s',len(data),b'BIN\0')+data)
