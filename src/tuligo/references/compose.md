# 从静态建筑模型生成出图方案

适用于已有米制静态 GLB 的建筑外景与工业场地。助手把用户指定的对象和视角转成参数。已经锁定镜头、材质、场地或原始参考的项目，应优先从已有计划改稿。

```powershell
tuligo compose site.glb study --landscape --render draft --json
tuligo compose site.glb study2 --focus "office=AdminBuilding*" --focus "water=Clar*" --light day --json
```

输入一次模型。程序读取各节点的世界坐标范围，按显式材质名推荐工业外景材质，生成明亮日光或偏暖侧光。材质参数来自本地工业外景试渲，保存在 assets/industrial-day.json。不会把其他工程的构件位置、相机、尺寸或验收结论套进本项目。

默认只编制方案。可选 --render draft 出总览和首个局部的 960 宽小样，--render all 按计划出全组。未指定局部时会在两个不同方位的全景之外，依据同名前缀构件的数量和占据体积选取最多三个局部。--details 0 可只保留总览。指定 --focus 时以用户选择为准，等号右侧匹配 GLB 节点名，支持通配符。生成的机位通过包围盒与五条视线粗略排除遮挡，不能替代实际看图。

## 目录内可以直接修改的内容

- plan.json 绑定源 GLB 的哈希，包含相机、光照方向、采样和分辨率。两种光照为 side 和 day。源模型保持不变。
- art.json 是材质与灯光配方。自动匹配是建议。未知材质保留原名。遇到内嵌贴图、透明材质或顶点色，自动渲染暂停，先核对原有表现和贴图绑定。
- index.json 记录构件分组、机位目标、材质映射、未识别项和视觉风险。按需用 brief 的 --section 参数读取。
- --landscape 针对水平跨度 15 至 3000 米的场地生成独立的外围地面和树带。只在识别出的矩形草地内建议内侧植物，避开其他构件的水平包围盒。运动场地的草坪材质另列提示。树木、铺装颜色和地面均属示意。坡地、多层平台、场地不规则或有地下构筑物时请核对高程和占用，可省略此开关。

## 改稿

保留上版目录，另存改过的计划及配方。先预估重算范围，再出受影响的图。新目录直接引用上版通过校验的工作文件，依赖原目录仍可访问。

```powershell
tuligo batch study/plan.json run1 --json
tuligo batch study/revised.json --previous run1 --check --json
tuligo batch study/revised.json run2 --previous run1 --json
tuligo batch study/revised.json run2 --status --json
```

同一视角改名或重排不触发重算。模型、布景、全局照明和材质变化可能影响所有机位的反射和阴影。单独改变一个机位的镜头或预算，只重算这一机位。历史回执或图像校验不通过时不能复用。来源和逐图计时见 report-*.json，rendered_now 标明本轮是否重新出图。更换参数时新建批次，原批次中断才用 --resume。

## 大型复核报告

```powershell
tuligo brief rev/status.json --section blockers --group-by kind --limit 10 --json
tuligo brief rev/scan.json --section issues --group-by family --limit 10 --json
tuligo brief rev/scan.json --section issues --group-by family --group "POSSIBLE_OVERLAP / Screen_Bar + Screen_Water" --limit 3 --json
```

按原因或构件名称族排序，索引从零开始。组内保留每条原始记录，按数字后缀分组不能证明所有成员几何相同。修正生成规则后仍须逐项复核。任何视觉方案、复用结果和分组统计均不能作为工程验收。
