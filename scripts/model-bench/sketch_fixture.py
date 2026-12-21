"""Disposable SketchUp 2024 native-file fixture. No UI or production assets."""
import ctypes as c
import os
from pathlib import Path


class Ref(c.Structure):
    _fields_ = [('ptr', c.c_void_p)]


class Point(c.Structure):
    _fields_ = [('x', c.c_double), ('y', c.c_double), ('z', c.c_double)]


class Box(c.Structure):
    _fields_ = [('lo', Point), ('hi', Point)]


def interface():
    path = Path(os.environ['ProgramFiles']) / 'SketchUp' / 'SketchUp 2024' / 'SketchUpAPI.dll'
    with os.add_dll_directory(str(path.parent)):
        api = c.CDLL(str(path))
    api.SUInitialize.restype = api.SUTerminate.restype = None
    api.SUGroupToDrawingElement.restype = Ref
    return api


class Sketch:
    def __enter__(self):
        self.api = interface()
        self.api.SUInitialize()
        return self

    def __exit__(self, *_):
        self.api.SUTerminate()

    def call(self, fn, *args):
        result = getattr(self.api, 'SU' + fn)(*args)
        if result:
            raise RuntimeError((fn, result))

    def ref(self, fn, *args):
        value = Ref()
        self.call(fn, *args, c.byref(value))
        return value

    def build(self, path, parts):
        model = self.ref('ModelCreate')
        try:
            top = self.ref('ModelGetEntities', model)
            for item in parts:
                x, y, z, w, d, h = item
                group = self.ref('GroupCreate')
                self.call('EntitiesAddGroup', top, group)
                ents = self.ref('GroupGetEntities', group)
                points = [Point((x + i*w)/25.4, (y + j*d)/25.4, (z + k*h)/25.4)
                          for k in range(2) for i, j in [(0, 0), (1, 0), (1, 1), (0, 1)]]
                faces = (Ref*6)()
                for n, indices in enumerate([(3,2,1,0), (4,5,6,7), (0,1,5,4),
                                             (1,2,6,5), (2,3,7,6), (3,0,4,7)]):
                    vertices = (Point*4)(*(points[i] for i in indices))
                    self.call('FaceCreateSimple', c.byref(faces[n]), vertices, c.c_size_t(4))
                self.call('EntitiesAddFaces', ents, c.c_size_t(6), faces)
            self.call('ModelSaveToFile', model, bytes(path))
        finally:
            self.call('ModelRelease', c.byref(model))

    def read(self, path):
        model = Ref()
        self.call('ModelCreateFromFile', c.byref(model), bytes(path))
        try:
            ents = self.ref('ModelGetEntities', model)
            count = c.c_size_t()
            self.call('EntitiesGetNumGroups', ents, c.byref(count))
            groups = (Ref*count.value)()
            self.call('EntitiesGetGroups', ents, count, groups, c.byref(count))
            out = []
            for group in groups:
                bb = Box()
                self.call('DrawingElementGetBoundingBox', self.api.SUGroupToDrawingElement(group), c.byref(bb))
                sub = self.ref('GroupGetEntities', group)
                faces = c.c_size_t()
                self.call('EntitiesGetNumFaces', sub, c.byref(faces))
                lo = [getattr(bb.lo, a) for a in 'xyz']
                size = [getattr(bb.hi, a)-lo[i] for i, a in enumerate('xyz')]
                out.append([round(v*25.4, 3) for v in lo+size]+[faces.value])
            return sorted(out)
        finally:
            self.call('ModelRelease', c.byref(model))
