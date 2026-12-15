"""生成 corpus/synthetic 里的手工样本。只在需要重建样本时运行一次。"""
import json, sys, zipfile

out = sys.argv[1]
FIXED = (1980, 1, 1, 0, 0, 0)

def write(path, entries):
    with zipfile.ZipFile(path, "w") as z:
        for name, data, method in entries:
            info = zipfile.ZipInfo(name, FIXED)
            info.compress_type = method
            z.writestr(info, data)

# 带大量「软件不认识的字段」的现代文件：缩略图、图片资源、标记、备注、自由主题、
# 概要、关系线、主题链接，以及各种写法的数字。content.json 故意手写，保留原始文本。
content = r'''[
 {"id":"s1","class":"sheet","title":"筹备",
  "rootTopic":{"id":"root","class":"topic","title":"发布会","structureClass":"org.xmind.ui.map.unbalanced",
   "customField":{"z":1,"a":[1.0,2.50,1e3,12345678901234567890]},
   "children":{"attached":[
     {"id":"a","title":"内容","branch":"folded","markers":[{"markerId":"priority-1"}],
      "notes":{"plain":{"content":"两段\n备注"}},
      "children":{"attached":[
        {"id":"a1","title":"讲稿","labels":["重要"],"href":"xmind:#b1",
         "children":{"attached":[{"id":"a11","title":"第二版"}]}},
        {"id":"a2","title":"演示","image":{"src":"xap:resources/pixel.png","width":1,"height":1}}]}},
     {"id":"b","title":"场地",
      "summaries":[{"id":"sm","range":"(0,0)","topicId":"sum"}],
      "children":{"attached":[{"id":"b1","title":"投影"}],"summary":[{"id":"sum","title":"覆盖全天"}]}},
     {"id":"c","title":"确认"},
     {"id":"d","titleUnedited":true,"children":{"attached":[]}}],
    "detached":[{"id":"f","title":"自由主题","position":{"x":120.5,"y":-40}}]}},
  "relationships":[{"id":"rel","end1Id":"a2","end2Id":"c","title":"依赖"}],
  "theme":{"id":"t","map":{"properties":{"svg:fill":"#ffffff"}}},
  "zzUnknownSheetField":[null,true,{"k":"v"}]},
 {"id":"s2","class":"sheet","title":"值班",
  "rootTopic":{"id":"r2","class":"topic","title":"现场值班",
   "children":{"attached":[{"id":"am","title":"上午"},{"id":"pm","title":"下午"},{"id":"ok","title":"确认"}]}}}
]'''
json.loads(content)  # 确认是合法 JSON
png = bytes.fromhex(
    "89504e470d0a1a0a0000000d4948445200000001000000010806000000"
    "1f15c4890000000d49444154789c6360606060000000050001a5f645400000000049454e44ae426082")
write(f"{out}/unknown-fields.xmind", [
    ("content.json", content, zipfile.ZIP_DEFLATED),
    ("metadata.json", '{"creator":{"name":"fixture","version":"1"}}', zipfile.ZIP_DEFLATED),
    ("content.xml", '<?xml version="1.0"?><xmap-content><sheet/></xmap-content>', zipfile.ZIP_DEFLATED),
    ("Thumbnails/thumbnail.png", png, zipfile.ZIP_STORED),
    ("resources/pixel.png", png, zipfile.ZIP_STORED),
    ("manifest.json", '{"file-entries":{"content.json":{},"metadata.json":{},"content.xml":{},'
                      '"Thumbnails/thumbnail.png":{},"resources/pixel.png":{}}}', zipfile.ZIP_DEFLATED),
])

# 只有 content.xml 的早期格式：应当只读打开，原样另存。
write(f"{out}/legacy-xml-only.xmind", [
    ("content.xml", '<?xml version="1.0" encoding="UTF-8"?><xmap-content version="2.0">'
                    '<sheet id="s"><topic id="r"><title>旧版</title></topic></sheet></xmap-content>',
     zipfile.ZIP_DEFLATED),
    ("meta.xml", '<?xml version="1.0"?><meta version="2.0"/>', zipfile.ZIP_DEFLATED),
    ("META-INF/manifest.xml", '<?xml version="1.0"?><manifest/>', zipfile.ZIP_DEFLATED),
])
